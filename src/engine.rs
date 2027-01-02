use std::path::Path;
use crate::gradient::{Gradient, GradientStyle};
use eframe::egui::Pos2;
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::{DateTime, Local, Utc};
use image::{ImageFormat, RgbaImage};

use crate::canvas::{Adjustments, CanvasSpec, DirtyRect, Layer, Selection, composite_layers, composite_layers_rect, MAX_CANVAS_DIM, MIN_CANVAS_DIM};
use crate::config::{ConfigStore, EngineConfig};
use crate::error::{PhotoRustError, Result};
use crate::projects::{ProjectMeta, ProjectsStore};
use crate::style::LayerStyle;

#[path = "layer_ops.rs"]
mod layer_ops;

#[derive(Debug, Clone)]
pub enum SaveOutcome {
    Added {
        project_id: String,
        timestamp: DateTime<Local>,
    },
    Updated {
        project_id: String,
        timestamp: DateTime<Local>,
    },
}

impl SaveOutcome {
    pub fn timestamp(&self) -> DateTime<Local> {
        match self {
            SaveOutcome::Added { timestamp, .. } | SaveOutcome::Updated { timestamp, .. } => {
                *timestamp
            }
        }
    }

    pub fn verb(&self) -> &'static str {
        match self {
            SaveOutcome::Added { .. } => "Saved new project",
            SaveOutcome::Updated { .. } => "Saved",
        }
    }

    pub fn status_message(&self) -> String {
        format!("{} at {}", self.verb(), self.timestamp().format("%H:%M:%S"))
    }
}

/// A ruler guide, in canvas pixels from the left (vertical) or top.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Guide {
    pub vertical: bool,
    pub position: i32,
}

/// One undo step: layers, active layer and canvas size.
#[derive(Debug, Clone)]
pub(crate) struct Snapshot {
    /// What the edit after this state is called in the History panel.
    name: &'static str,
    layers: Vec<Layer>,
    channels: Vec<Layer>,
    guides: Vec<Guide>,
    active_layer: usize,
    size: (u32, u32),
    resolution: f32,
    /// Set only for steps that moved the selection, so that undo moves it back.
    selection: Option<Option<Selection>>,
}

#[derive(Debug, Clone)]
pub struct ActiveProject {
    pub meta: ProjectMeta,
    pub layers: Vec<Layer>,
    pub active_layer: usize,
    pub dirty: bool,
    pub persisted: bool,
    /// The PSD chosen with Save As; Save writes it too.
    pub file: Option<std::path::PathBuf>,
    pub last_saved_at: Option<DateTime<Local>>,
    pub composite_dirty: bool,
    pub dirty_rect: Option<DirtyRect>,
    pub composite_cache: Vec<u8>,
    preview_original: Option<(usize, Vec<u8>)>,
    /// The picture as it was opened or created: width, height, pixels.
    pub original: (u32, u32, Vec<u8>),
    /// Edits are limited to this part of the canvas; `None` means all of it.
    pub selection: Option<Selection>,
    /// What the last Deselect dropped, for Reselect.
    pub deselected: Option<Selection>,
    undo_stack: Vec<Snapshot>,
    /// Named states kept until the document is closed.
    snapshots: Vec<(String, Snapshot)>,
    snapshots_made: usize,
    /// Saved selections (alpha channels).
    pub channels: Vec<Layer>,
    pub guides: Vec<Guide>,
    /// The Pen tool's work path. Not saved and not an undo step.
    pub path: Option<crate::path::VectorPath>,
    pub timelapse: Option<crate::timelapse::Timelapse>,
    redo_stack: Vec<Snapshot>,
    layer_counter: usize,
    /// Undo depth when the current task began; its steps are merged when it ends.
    task: Option<usize>,
    /// The picture or PSD this document was read from or saved to.
    pub source: Option<std::path::PathBuf>,
}

impl ActiveProject {
    /// Moves guides with the canvas and drops those that fall outside it.
    pub(crate) fn move_guides(&mut self, to: impl Fn(bool, i32) -> i32) {
        let (width, height) = (self.meta.width as i32, self.meta.height as i32);
        for g in &mut self.guides {
            g.position = to(g.vertical, g.position);
        }
        self.guides.retain(|g| (0..=if g.vertical { width } else { height }).contains(&g.position));
    }

    /// Takes the selected layer and the layer numbering of `from`.
    pub(crate) fn take_content(&mut self, from: &ActiveProject) {
        (self.active_layer, self.layer_counter) = (from.active_layer, from.layer_counter);
    }

    pub fn next_layer_id(&mut self) -> String {
        self.layer_counter += 1;
        format!("layer-{}", self.layer_counter)
    }

    pub fn in_task(&self) -> bool {
        self.task.is_some()
    }

    /// Undo and redo steps available.
    pub fn history_len(&self) -> (usize, usize) {
        (self.undo_stack.len(), self.redo_stack.len())
    }

    /// Names of all steps, oldest first, including those that were undone.
    pub fn history_names(&self) -> Vec<&'static str> {
        self.undo_stack.iter().chain(self.redo_stack.iter().rev()).map(|s| s.name).collect()
    }

    pub fn snapshot_names(&self) -> Vec<String> {
        self.snapshots.iter().map(|(name, _)| name.clone()).collect()
    }

    pub fn current_layer(&self) -> Option<&Layer> {
        self.layers.get(self.active_layer)
    }

    pub fn current_layer_mut(&mut self) -> Option<&mut Layer> {
        self.layers.get_mut(self.active_layer)
    }

    fn snapshot(&self, name: &'static str) -> Snapshot {
        Snapshot { name, layers: self.layers.clone(), channels: self.channels.clone(), guides: self.guides.clone(), active_layer: self.active_layer, size: (self.meta.width, self.meta.height), resolution: self.meta.resolution, selection: None }
    }

    fn restore(&mut self, s: Snapshot) {
        if s.size != (self.meta.width, self.meta.height) {
            self.selection = None;
        }
        (self.meta.width, self.meta.height) = s.size;
        self.meta.resolution = s.resolution;
        if let Some(selection) = s.selection {
            self.selection = selection;
        }
        self.layers = s.layers;
        self.channels = s.channels;
        self.guides = s.guides;
        self.active_layer = s.active_layer.min(self.layers.len().saturating_sub(1));
        self.mark_dirty();
    }

    /// Undoes the parts of the last edit that fell outside the selection. Call after
    /// changing pixels of the active layer; `area` narrows the work to a brush dab.
    /// A layer as it was when the latest undo step was taken.
    pub fn layer_before_edit(&self, idx: usize) -> Option<&Layer> {
        self.undo_stack.last().and_then(|s| s.layers.get(idx))
    }

    pub fn clip_to_selection(&mut self, area: Option<DirtyRect>) {
        let idx = self.active_layer;
        let before = self.undo_stack.last().and_then(|s| s.layers.get(idx));
        if let (Some(sel), Some(before), Some(layer)) = (&self.selection, before, self.layers.get_mut(idx)) {
            let area = area.map_or((i32::MIN, i32::MIN, i32::MAX, i32::MAX), |r| {
                (r.x0 as i32, r.y0 as i32, r.x1 as i32, r.y1 as i32)
            });
            sel.keep_outside(layer, before, area);
        }
    }

    pub fn mark_dirty(&mut self) {
        self.dirty = true;
        self.composite_dirty = true;
        self.dirty_rect = None;
    }

    pub fn mark_dirty_rect(&mut self, rect: DirtyRect) {
        self.dirty = true;
        if self.layers.iter().any(|l| l.style != Default::default() || l.mask.as_ref().is_some_and(|m| m.feather() > 0.0)) {
            self.mark_dirty();
        } else if !self.composite_dirty {
            DirtyRect::merge_into(&mut self.dirty_rect, rect);
        }
    }

    pub fn composite(&mut self) -> &[u8] {
        if self.composite_dirty || self.composite_cache.is_empty() {
            self.composite_cache =
                composite_layers(self.meta.width, self.meta.height, &self.layers);
            self.composite_dirty = false;
            self.dirty_rect = None;
        } else if let Some(rect) = self.dirty_rect.take() {
            composite_layers_rect(
                self.meta.width,
                self.meta.height,
                &self.layers,
                rect,
                &mut self.composite_cache,
            );
        }
        &self.composite_cache
    }

    /// Updates `composite_cache` incrementally. Returns:
    /// - `Some(Some(rect))` if only `rect` changed (fast partial GPU upload)
    /// - `Some(None)` if the full canvas needs re-uploading
    /// - `None` if nothing changed
    pub fn sync_composite(&mut self) -> Option<Option<DirtyRect>> {
        if self.composite_dirty || self.composite_cache.is_empty() {
            self.composite_cache =
                composite_layers(self.meta.width, self.meta.height, &self.layers);
            self.composite_dirty = false;
            self.dirty_rect = None;
            Some(None)
        } else if let Some(rect) = self.dirty_rect.take() {
            composite_layers_rect(
                self.meta.width,
                self.meta.height,
                &self.layers,
                rect,
                &mut self.composite_cache,
            );
            Some(Some(rect))
        } else {
            None
        }
    }

    pub fn has_live_preview(&self) -> bool {
        self.preview_original.is_some()
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }
}

pub struct RustEngine {
    /// What Filter > Last Filter repeats.
    pub last_filter: Option<crate::filters::Filter>,
    pub projects: ProjectsStore,
    pub config_store: ConfigStore,
    pub config: EngineConfig,
    pub active: Option<ActiveProject>,
    /// Open documents behind the active one, in tab order.
    pub others: Vec<ActiveProject>,
    /// Tab position of the active document.
    pub slot: usize,
    pub running: bool,
    /// What Edit > Fill uses for Pattern.
    pub pattern: crate::pattern::Pattern,
    pub actions: crate::actions::Actions,
    /// Slice rectangles by document id; kept until the app closes.
    pub slices: std::collections::HashMap<String, Vec<[i32; 4]>>,
}

/// What Fade works from: the active layer before and after the last edit.
pub struct FadeSource {
    pub size: (u32, u32),
    pub before: Vec<u8>,
    pub after: Vec<u8>,
}

impl RustEngine {
    pub fn new(projects: ProjectsStore, config_store: ConfigStore) -> Self {
        let config = config_store.read_config().unwrap_or_default();
        let mut engine = Self {
            last_filter: None,
            projects,
            config_store,
            config,
            active: None,
            others: Vec::new(),
            slot: 0,
            running: true,
            pattern: Default::default(),
            actions: Default::default(),
            slices: Default::default(),
        };
        engine.load_actions();
        engine
    }

    pub fn with_defaults() -> Self {
        Self::new(ProjectsStore::default_store(), ConfigStore::default_store())
    }

    fn ensure_running(&self) -> Result<()> {
        if !self.running {
            return Err(PhotoRustError::EngineStopped);
        }
        Ok(())
    }

    /// Puts the active document back among the others, ahead of a new one.
    fn park_active(&mut self) {
        if let Some(active) = self.active.take() {
            self.others.insert(self.slot.min(self.others.len()), active);
        }
        self.slot = self.others.len();
    }

    /// Names of the open documents in tab order.
    pub fn document_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.others.iter().map(|d| d.meta.name.clone()).collect();
        if let Some(a) = &self.active {
            names.insert(self.slot.min(names.len()), a.meta.name.clone());
        }
        names
    }

    /// Makes the document in tab `tab` the active one.
    pub fn switch_to(&mut self, tab: usize) {
        if tab == self.slot || tab > self.others.len() || self.active.is_none() {
            return;
        }
        self.park_active();
        self.slot = tab;
        let mut next = self.others.remove(tab);
        next.mark_dirty();
        self.active = Some(next);
    }

    /// UML: Eng::runProject() — reads engine config and initializes a new active project.
    pub fn run_project(&mut self, spec: CanvasSpec) -> Result<EngineConfig> {
        self.ensure_running()?;
        spec.validate()?;

        // UML: Eng -> Config : readConfig()
        let cfg = self.config_store.read_config()?;
        self.config = cfg.clone();

        let id = generate_id("proj");
        let now = Utc::now();
        let name = if spec.name.trim().is_empty() {
            "Untitled Project".to_string()
        } else {
            spec.name.trim().to_string()
        };

        let meta = ProjectMeta {
            id,
            name,
            width: spec.width,
            height: spec.height,
            background: spec.background,
            layer_count: 1,
            created_at: now,
            updated_at: now,
            resolution: crate::projects::DEFAULT_RESOLUTION,
        };

        let mut bg_layer = Layer::new_filled(
            "layer-0".into(),
            "Background".into(),
            spec.width,
            spec.height,
            spec.background,
        );
        (bg_layer.locked, bg_layer.background) = (true, true);

        let composite_cache = composite_layers(meta.width, meta.height, std::slice::from_ref(&bg_layer));

        let original = (meta.width, meta.height, composite_cache.clone());
        self.park_active();
        self.active = Some(ActiveProject {
            original,
            meta,
            layers: vec![bg_layer],
            active_layer: 0,
            dirty: true,
            persisted: false,
            file: None,
            last_saved_at: None,
            composite_dirty: false,
            dirty_rect: None,
            composite_cache,
            preview_original: None,
            selection: None,
            deselected: None,
            undo_stack: Vec::new(),
            snapshots: Vec::new(),
            snapshots_made: 0,
            guides: Vec::new(),
            path: None,
            source: None,
            timelapse: None,
            channels: Vec::new(),
            redo_stack: Vec::new(),
            layer_counter: 1,
            task: None,
        });

        Ok(cfg)
    }

    /// Starts a project the size of an image file, with the image as its background layer.
    pub fn open_image(&mut self, path: &Path) -> Result<()> {
        self.read_image(path)?;
        self.remember_file(path);
        Ok(())
    }

    pub(crate) fn read_image(&mut self, path: &Path) -> Result<()> {
        if path.extension().is_some_and(|x| x.eq_ignore_ascii_case("psd")) {
            return self.open_psd(path);
        }
        let picture = image::open(path)?.to_rgba8();
        let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Untitled").to_string();
        let (width, height) = picture.dimensions();
        self.run_project(CanvasSpec { name, width, height, background: [0; 4] })?;
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        active.layers[0].pixels = picture.into_raw();
        active.mark_dirty();
        active.original.2 = active.layers[0].pixels.clone();
        Ok(())
    }

    fn open_psd(&mut self, path: &Path) -> Result<()> {
        let (width, height, layers) = crate::psd::read(&std::fs::read(path)?)?;
        let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Untitled").to_string();
        self.run_project(CanvasSpec { name, width, height, background: [0; 4] })?;
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        active.active_layer = layers.len() - 1;
        active.layer_counter = next_counter(&layers);
        active.layers = layers;
        active.original.2 = composite_layers(width, height, &active.layers);
        active.mark_dirty();
        Ok(())
    }

    /// Opens an existing persisted project from the Projects store.
    pub fn open_project(&mut self, project_id: &str) -> Result<EngineConfig> {
        self.ensure_running()?;

        // UML: Eng -> Config : readConfig()
        let cfg = self.config_store.read_config()?;
        self.config = cfg.clone();

        // A document that is already open is shown, not loaded a second time.
        if self.active.as_ref().is_some_and(|a| a.meta.id == project_id) {
            return Ok(cfg);
        }
        if let Some(i) = self.others.iter().position(|d| d.meta.id == project_id) {
            self.switch_to(if i < self.slot { i } else { i + 1 });
            return Ok(cfg);
        }
        let (meta, stored) = self.projects.load_project(project_id)?;
        let guides = self.projects.read_guides(&meta.id)?;
        let (channels, layers): (Vec<Layer>, Vec<Layer>) = stored.into_iter().partition(|l| l.channel);
        let active_layer = layers.len().saturating_sub(1);
        let layer_counter = next_counter(&layers);
        let composite_cache = composite_layers(meta.width, meta.height, &layers);

        let original = (meta.width, meta.height, composite_cache.clone());
        self.park_active();
        self.active = Some(ActiveProject {
            original,
            meta,
            layers,
            active_layer,
            dirty: false,
            persisted: true,
            file: None,
            last_saved_at: Some(Local::now()),
            composite_dirty: false,
            dirty_rect: None,
            composite_cache,
            preview_original: None,
            selection: None,
            deselected: None,
            undo_stack: Vec::new(),
            snapshots: Vec::new(),
            snapshots_made: 0,
            channels,
            guides,
            path: None,
            source: None,
            timelapse: None,
            redo_stack: Vec::new(),
            layer_counter,
            task: None,
        });

        Ok(cfg)
    }

    /// UML: Eng::saveProject() — branches between updateState() and addProject().
    pub fn save_project(&mut self) -> Result<SaveOutcome> {
        self.ensure_running()?;
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;

        let stored: Vec<Layer> = active.layers.iter().chain(&active.channels).cloned().collect();
        let exists = self.projects.project_exists(&active.meta.id)?;
        let outcome = if exists {
            // UML: Eng -> PI : updateState()
            let updated = self.projects.update_state(&active.meta, &stored)?;
            active.meta = updated;
            SaveOutcome::Updated {
                project_id: active.meta.id.clone(),
                timestamp: Local::now(),
            }
        } else {
            // UML: Eng -> PI : addProject()
            let added = self.projects.add_project(&active.meta, &stored)?;
            active.meta = added;
            SaveOutcome::Added {
                project_id: active.meta.id.clone(),
                timestamp: Local::now(),
            }
        };

        self.projects.write_guides(&active.meta.id, &active.guides)?;

        if let Some(file) = active.file.clone() {
            let pixels = active.composite().to_vec();
            std::fs::write(file, crate::psd::write(active.meta.width, active.meta.height, &active.layers, &pixels))?;
        }
        active.dirty = false;
        active.persisted = true;
        active.last_saved_at = Some(outcome.timestamp());
        Ok(outcome)
    }

    /// Save As. A PSD becomes the document's file and gives it its name; any
    /// other format is written as a copy.
    pub fn save_as(&mut self, path: &Path, quality: u8) -> Result<()> {
        if !path.extension().is_some_and(|x| x.eq_ignore_ascii_case("psd")) {
            return self.export_with_quality(path, quality);
        }
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        let before = (active.meta.name.clone(), active.file.replace(path.to_path_buf()));
        if let Some(stem) = path.file_stem() {
            active.meta.name = stem.to_string_lossy().into_owned();
        }
        let saved = self.save_project();
        if saved.is_err()
            && let Some(active) = self.active.as_mut()
        {
            (active.meta.name, active.file) = before;
        }
        if saved.is_ok() {
            self.remember_file(path);
        }
        saved.map(|_| ())
    }

    /// UML: Eng::retireProject(save) — optionally saves then closes the active project.
    pub fn retire_project(&mut self, save: bool) -> Result<Option<SaveOutcome>> {
        self.ensure_running()?;
        if self.active.is_none() {
            return Err(PhotoRustError::NoActiveProject);
        }
        let saved = if save {
            Some(self.save_project()?)
        } else {
            None
        };
        self.active = None;
        if !self.others.is_empty() {
            self.slot = self.slot.min(self.others.len() - 1);
            let mut next = self.others.remove(self.slot);
            next.mark_dirty();
            self.active = Some(next);
        }
        Ok(saved)
    }

    /// UML: Eng::checkProject() — checks whether a project is currently open.
    pub fn check_project(&self) -> Option<&ProjectMeta> {
        self.active.as_ref().map(|a| &a.meta)
    }

    /// UML: Eng::stopEngine() — cleanly shuts down the engine.
    pub fn stop_engine(&mut self) {
        self.active = None;
        self.running = false;
    }

    pub fn push_undo_snapshot(&mut self, name: &'static str) {
        // A pending adjustment preview becomes its own undo step before any other edit.
        self.commit_live_preview();
        self.record_frame();
        let max_steps = self.config.max_undo_steps.max(1);
        if let Some(active) = self.active.as_mut() {
            let now = active.snapshot(name);
            active.undo_stack.push(now);
            if active.task.is_none() && active.undo_stack.len() > max_steps {
                active.undo_stack.remove(0);
            }
            active.redo_stack.clear();
        }
    }

    /// Starts a task: the steps taken until `end_task` are undone together.
    pub fn begin_task(&mut self) {
        self.commit_live_preview();
        if let Some(active) = self.active.as_mut() {
            active.task = Some(active.undo_stack.len());
        }
    }

    pub fn end_task(&mut self, name: &'static str) {
        self.commit_live_preview();
        let max_steps = self.config.max_undo_steps.max(1);
        let Some(active) = self.active.as_mut() else {
            return;
        };
        let Some(start) = active.task.take() else {
            return;
        };
        if start < active.undo_stack.len() {
            let selection = active.undo_stack[start..].iter().find_map(|s| s.selection.clone());
            active.undo_stack.truncate(start + 1);
            active.undo_stack[start].name = name;
            active.undo_stack[start].selection = selection;
            let extra = active.undo_stack.len().saturating_sub(max_steps);
            active.undo_stack.drain(..extra);
        }
    }

    /// Draws a rectangle or ellipse, given in canvas pixels, on the active layer.
    pub fn draw_shape(&mut self, ellipse: bool, from: (i32, i32), to: (i32, i32), color: [u8; 4], filled: bool, stroke: u32) -> Result<()> {
        self.ensure_paintable()?;
        let layer = self.active.as_ref().and_then(|a| a.current_layer()).ok_or(PhotoRustError::NoActiveProject)?;
        let (x0, y0, x1, y1) = (from.0 - layer.x, from.1 - layer.y, to.0 - layer.x, to.1 - layer.y);
        if x0.max(x1) < 0 || y0.max(y1) < 0 || x0.min(x1) >= layer.width as i32 || y0.min(y1) >= layer.height as i32 {
            return Err(PhotoRustError::OutsideLayer);
        }
        self.push_undo_snapshot("Shape");
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        if let Some(layer) = active.current_layer_mut() {
            if ellipse {
                layer.draw_ellipse(x0, y0, x1, y1, color, filled, stroke);
            } else {
                layer.draw_rect(x0, y0, x1, y1, color, filled, stroke);
            }
            active.clip_to_selection(None);
            active.mark_dirty();
        }
        Ok(())
    }

    /// Starts an undo step for an edit that also moves the selection.
    pub fn push_move_snapshot(&mut self, name: &'static str) {
        self.push_undo_snapshot(name);
        if let Some(active) = self.active.as_mut()
            && let Some(step) = active.undo_stack.last_mut()
        {
            step.selection = Some(active.selection.clone());
        }
    }

    /// Keeps the document as it is now under a new name, and returns the name.
    pub fn take_snapshot(&mut self) -> Result<String> {
        self.commit_live_preview();
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        active.snapshots_made += 1;
        let name = format!("Snapshot {}", active.snapshots_made);
        let state = active.snapshot("Snapshot");
        active.snapshots.push((name.clone(), state));
        Ok(name)
    }

    /// Goes back to a snapshot as an ordinary, undoable step. False when there is none.
    pub fn restore_snapshot(&mut self, name: &str) -> bool {
        let found = self.active.as_ref().and_then(|a| a.snapshots.iter().find(|(n, _)| n == name));
        let Some(state) = found.map(|(_, s)| s.clone()) else {
            return false;
        };
        self.push_undo_snapshot("Snapshot");
        if let Some(active) = self.active.as_mut() {
            active.restore(state);
        }
        true
    }

    pub fn delete_snapshot(&mut self, name: &str) {
        if let Some(active) = self.active.as_mut() {
            active.snapshots.retain(|(n, _)| n != name);
        }
    }

    /// A new type layer holding `data`.
    pub fn add_text(&mut self, data: crate::text::TextData) -> Result<usize> {
        let index = self.add_layer(Some(data.text.lines().next().unwrap_or("Text").chars().take(30).collect()))?;
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        let (cw, ch) = (active.meta.width, active.meta.height);
        if let Some(layer) = active.layers.get_mut(index) {
            data.render(layer, cw, ch);
            layer.text = Some(Box::new(data));
        }
        active.mark_dirty();
        Ok(index)
    }

    /// One whole brush or eraser stroke through canvas points.
    pub fn paint_stroke(&mut self, points: &[Pos2], brush: crate::brush::Brush) -> bool {
        let Some((&start, rest)) = points.split_first() else { return false };
        if self.active.as_ref().and_then(|a| a.current_layer()).is_none() {
            return false;
        }
        self.push_undo_snapshot(if brush.erase { "Eraser" } else { "Brush Tool" });
        let Some(active) = self.active.as_mut() else { return false };
        let (cw, ch) = (active.meta.width, active.meta.height);
        let Some(layer) = active.current_layer_mut() else { return false };
        layer.cover(cw, ch, [0; 4]);
        let origin = eframe::egui::Vec2::new(layer.x as f32, layer.y as f32);
        let (mut stroke, _) = crate::brush::Stroke::begin(layer, brush, start - origin);
        for &p in rest {
            stroke.extend(layer, p - origin);
        }
        active.clip_to_selection(None);
        active.mark_dirty();
        true
    }

    /// One whole clone or healing stroke. The first point reads from `source`.
    pub fn clone_stroke(&mut self, source: Pos2, points: &[Pos2], radius: f32, hardness: f32, heal: bool) -> bool {
        let Some(&start) = points.first() else { return false };
        if self.active.as_ref().and_then(|a| a.current_layer()).is_none() {
            return false;
        }
        self.push_undo_snapshot(if heal { "Healing Brush" } else { "Clone Stamp" });
        let Some(active) = self.active.as_mut() else { return false };
        let Some(layer) = active.current_layer_mut() else { return false };
        let before = layer.clone();
        let offset = ((source.x - start.x).round() as i32, (source.y - start.y).round() as i32);
        // Dabs close enough together to leave no gaps between the given points.
        let step = (radius * 0.25).max(1.0);
        let mut last = start;
        for &p in points {
            let count = ((p - last).length() / step).ceil().max(1.0) as u32;
            for i in 1..=count {
                let at = last + (p - last) * (i as f32 / count as f32);
                let centre = (at.x - layer.x as f32, at.y - layer.y as f32);
                crate::retouch::clone_dab(layer, &before, centre, offset, radius, hardness);
            }
            last = p;
        }
        if heal {
            crate::retouch::heal(layer, &before, offset);
        }
        active.clip_to_selection(None);
        active.mark_dirty();
        true
    }

    /// Paints the gradient over the active layer, or its mask. False when nothing was painted.
    pub fn paint_gradient(&mut self, from: Pos2, to: Pos2, style: GradientStyle, gradient: &Gradient, opacity: f32, masking: bool) -> bool {
        if (to - from).length_sq() < 1.0 || self.active.is_none() {
            return false;
        }
        self.push_undo_snapshot("Gradient");
        let Some(active) = self.active.as_mut() else { return false };
        let (cw, ch) = (active.meta.width, active.meta.height);
        let at = |x: i32, y: i32| gradient.sample(style.position(from, to, Pos2::new(x as f32 + 0.5, y as f32 + 0.5)));
        let selection = active.selection.clone();
        let Some(layer) = active.current_layer_mut() else { return false };
        if masking {
            if let Some(mask) = layer.mask.as_mut() {
                for (x, y) in (0..ch as i32).flat_map(|y| (0..cw as i32).map(move |x| (x, y))) {
                    let [r, g, b, a] = at(x, y);
                    let cover = f32::from(selection.as_ref().map_or(255, |s| s.coverage(x, y))) / 255.0 * opacity * a / 255.0;
                    let gray = 0.299 * r + 0.587 * g + 0.114 * b;
                    let old = f32::from(mask.value(x, y));
                    mask.set(x, y, (old + (gray - old) * cover).round() as u8);
                }
            }
        } else {
            layer.cover(cw, ch, [0; 4]);
            let (lx, ly) = (layer.x, layer.y);
            for y in 0..ch as i32 {
                for x in 0..cw as i32 {
                    let (px, py) = ((x - lx) as u32, (y - ly) as u32);
                    let old = layer.get_pixel(px, py);
                    let new = at(x, y);
                    let (sa, da) = (opacity * new[3] / 255.0, f32::from(old[3]) / 255.0);
                    let oa = sa + da * (1.0 - sa);
                    if oa <= 0.0 {
                        continue;
                    }
                    let mix = |c: usize| ((new[c] * sa + f32::from(old[c]) * da * (1.0 - sa)) / oa).round() as u8;
                    layer.set_pixel(px, py, [mix(0), mix(1), mix(2), (oa * 255.0).round() as u8]);
                }
            }
            active.clip_to_selection(None);
        }
        active.mark_dirty();
        true
    }

    /// Runs `filter` on the mask of layer `idx`, starting from `original`.
    /// `None` puts the original back. No undo step is made.
    pub fn preview_mask_filter(&mut self, idx: usize, original: &[u8], filter: Option<crate::filters::Filter>) {
        let Some(active) = self.active.as_mut() else { return };
        let Some(mask) = active.layers.get_mut(idx).and_then(|l| l.mask.as_mut()) else { return };
        let mut gray = Layer::new_filled(String::new(), String::new(), mask.width, mask.height, [0, 0, 0, 255]);
        for (p, &v) in gray.pixels.as_chunks_mut::<4>().0.iter_mut().zip(original) {
            p[..3].fill(v);
        }
        if let Some(f) = filter {
            f.apply(&mut gray);
        }
        mask.set_data(gray.pixels.as_chunks::<4>().0.iter().map(|p| p[0]).collect());
        active.mark_dirty();
    }

    /// Applies a filter such as Levels or Minimum to the active layer's mask.
    pub fn filter_mask(&mut self, filter: crate::filters::Filter) -> bool {
        let Some(active) = self.active.as_ref() else { return false };
        let idx = active.active_layer;
        let Some(original) = active.current_layer().and_then(|l| l.mask.as_ref()).map(|m| m.data.clone()) else {
            return false;
        };
        self.push_undo_snapshot("Filter Mask");
        self.preview_mask_filter(idx, &original, Some(filter));
        true
    }

    /// Turns the active layer's content clockwise about its middle.
    pub fn rotate_layer_by(&mut self, degrees: f32) -> Result<()> {
        self.ensure_paintable()?;
        self.push_undo_snapshot("Rotate Layer");
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        let (cw, ch) = (active.meta.width, active.meta.height);
        if let Some(layer) = active.current_layer_mut() {
            let (src, bounds) = (layer.clone(), layer.content_bounds());
            layer.transform_rotated(&src, bounds, bounds, degrees.to_radians(), cw, ch);
            active.mark_dirty();
        }
        Ok(())
    }

    /// Bends the active layer's picture along a warp mesh, as one undo step.
    pub fn warp_layer(&mut self, mesh: &crate::warp::Mesh) -> Result<()> {
        self.ensure_unlocked()?;
        self.ensure_paintable()?;
        self.push_undo_snapshot("Warp");
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        let (cw, ch) = (active.meta.width, active.meta.height);
        if let Some(layer) = active.current_layer_mut() {
            let (src, bounds) = (layer.clone(), layer.content_bounds());
            crate::warp::warp(layer, &src, bounds, mesh, cw, ch);
            active.mark_dirty();
        }
        Ok(())
    }

    /// Adds the picture as it is now to a running timelapse.
    fn record_frame(&mut self) {
        let Some(active) = self.active.as_mut() else { return };
        if !active.timelapse.as_ref().is_some_and(|t| t.recording) {
            return;
        }
        // Compositing here must not use up what the canvas still has to redraw.
        let pending = (active.composite_dirty, active.dirty_rect);
        active.composite();
        (active.composite_dirty, active.dirty_rect) = pending;
        let (w, h) = (active.meta.width, active.meta.height);
        if let Some(t) = active.timelapse.as_mut() {
            t.capture(w, h, &active.composite_cache);
        }
    }

    /// Starts or resumes recording; replies with the frame count.
    pub fn timelapse_start(&mut self) -> Result<usize> {
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        active.timelapse.get_or_insert_default().recording = true;
        self.record_frame();
        Ok(self.timelapse_frames())
    }

    pub fn timelapse_pause(&mut self) -> Result<usize> {
        self.record_frame();
        let t = self.active.as_mut().and_then(|a| a.timelapse.as_mut()).ok_or_else(no_timelapse)?;
        t.recording = false;
        Ok(t.len())
    }

    fn timelapse_frames(&self) -> usize {
        self.active.as_ref().and_then(|a| a.timelapse.as_ref()).map_or(0, |t| t.len())
    }

    pub fn export_timelapse(&mut self, path: &Path, speed: f32) -> Result<usize> {
        self.record_frame();
        let t = self.active.as_ref().and_then(|a| a.timelapse.as_ref()).ok_or_else(no_timelapse)?;
        t.export(path, speed).map_err(PhotoRustError::Timelapse)?;
        Ok(t.len())
    }

    /// Selects the pixels inside the work path; an open path is closed by a straight side.
    pub fn select_path(&mut self) -> Result<()> {
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        let points = active.path.as_ref().map(|p| p.flatten()).unwrap_or_default();
        let size = (active.meta.width as usize, active.meta.height as usize);
        active.selection = Some(crate::selection::polygon(&points, size).ok_or(PhotoRustError::EmptyPath)?);
        Ok(())
    }

    /// Saved sets of adjustment layers, by name, kept beside the config file.
    pub fn adjustment_presets(&self) -> std::collections::BTreeMap<String, Vec<crate::filters::Filter>> {
        let file = self.config_store.path().with_file_name("adjustment_presets.json");
        std::fs::read(file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    /// Keeps the document's adjustment layers as a preset and returns its name.
    pub fn save_adjustment_preset(&mut self, name: Option<String>) -> Result<Option<String>> {
        let filters: Vec<_> = self.active.iter().flat_map(|a| a.layers.iter().filter_map(|l| l.adjustment)).collect();
        if filters.is_empty() {
            return Ok(None);
        }
        let mut all = self.adjustment_presets();
        let name = name.filter(|n| !n.trim().is_empty()).unwrap_or_else(|| {
            (1..).map(|n| format!("Preset {n}")).find(|n| !all.contains_key(n)).unwrap_or_default()
        });
        all.insert(name.clone(), filters);
        self.write_adjustment_presets(&all)?;
        Ok(Some(name))
    }

    pub fn delete_adjustment_preset(&mut self, name: &str) -> Result<bool> {
        let mut all = self.adjustment_presets();
        if all.remove(name).is_none() {
            return Ok(false);
        }
        self.write_adjustment_presets(&all)?;
        Ok(true)
    }

    fn write_adjustment_presets(&self, all: &std::collections::BTreeMap<String, Vec<crate::filters::Filter>>) -> Result<()> {
        let file = self.config_store.path().with_file_name("adjustment_presets.json");
        std::fs::write(file, serde_json::to_vec(all).map_err(std::io::Error::other)?)?;
        Ok(())
    }

    pub fn apply_adjustment_preset(&mut self, name: &str) -> Result<bool> {
        let Some(filters) = self.adjustment_presets().remove(name) else {
            return Ok(false);
        };
        for f in filters {
            self.add_adjustment_layer(f)?;
        }
        Ok(true)
    }

    pub fn channel_names(&self) -> Vec<String> {
        self.active.iter().flat_map(|a| a.channels.iter().map(|c| c.name.clone())).collect()
    }

    /// Keeps the selection as an alpha channel and returns its name.
    pub fn save_selection(&mut self, name: Option<String>) -> Result<String> {
        let active = self.active.as_ref().ok_or(PhotoRustError::NoActiveProject)?;
        let selection = active.selection.clone().ok_or(PhotoRustError::NoSelection)?;
        let (w, h) = (active.meta.width, active.meta.height);
        let name = name.filter(|n| !n.trim().is_empty()).unwrap_or_else(|| {
            let free = (1..).map(|n| format!("Alpha {n}")).find(|n| !active.channels.iter().any(|c| &c.name == n));
            free.unwrap_or_default()
        });
        if active.channels.iter().any(|c| c.name == name) {
            return Err(PhotoRustError::ChannelExists);
        }
        let mut mask = crate::mask::Mask::filled(w, h, 0);
        for (i, v) in mask.data.iter_mut().enumerate() {
            *v = selection.coverage((i % w as usize) as i32, (i / w as usize) as i32);
        }
        let mut channel = Layer::new_transparent(format!("channel-{name}"), name.clone(), 0, 0);
        (channel.channel, channel.mask) = (true, Some(Box::new(mask)));
        self.push_undo_snapshot("Save Selection");
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        active.channels.push(channel);
        active.dirty = true;
        Ok(name)
    }

    /// Selects what the channel holds. False when there is no such channel.
    pub fn load_selection(&mut self, name: &str) -> bool {
        let Some(active) = self.active.as_mut() else {
            return false;
        };
        let (w, h) = (active.meta.width as usize, active.meta.height as usize);
        let Some(mask) = active.channels.iter().find(|c| c.name == name).and_then(|c| c.mask.as_ref()) else {
            return false;
        };
        let values: Vec<u8> = (0..w * h).map(|i| mask.coverage((i % w) as i32, (i / w) as i32)).collect();
        active.selection = crate::selection::from_mask(&values, w, h);
        true
    }

    pub fn delete_channel(&mut self, name: &str) -> bool {
        if !self.channel_names().iter().any(|n| n == name) {
            return false;
        }
        self.push_undo_snapshot("Delete Channel");
        if let Some(active) = self.active.as_mut() {
            active.channels.retain(|c| c.name != name);
            active.dirty = true;
        }
        true
    }

    /// Tab number and id of each document that is not the active one.
    pub fn parked_tabs(&self) -> Vec<(usize, String)> {
        let tab = |i: usize| if i < self.slot { i } else { i + 1 };
        self.others.iter().enumerate().map(|(i, d)| (tab(i), d.meta.id.clone())).collect()
    }

    /// The other open documents as flat pictures, with their tab numbers.
    pub fn parked_pictures(&self) -> Vec<(usize, String, u32, u32, Vec<u8>)> {
        let tab = |i: usize| if i < self.slot { i } else { i + 1 };
        self.others.iter().enumerate().map(|(i, d)| (tab(i), d.meta.id.clone(), d.meta.width, d.meta.height, crate::canvas::composite_layers(d.meta.width, d.meta.height, &d.layers))).collect()
    }

    pub fn set_resolution(&mut self, ppi: f32) -> Result<()> {
        let meta = self.check_project().ok_or(PhotoRustError::NoActiveProject)?;
        if !(1.0..=2400.0).contains(&ppi) {
            return Err(PhotoRustError::BadResolution(ppi));
        }
        if meta.resolution == ppi {
            return Ok(());
        }
        self.push_undo_snapshot("Resolution");
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        active.meta.resolution = ppi;
        active.mark_dirty();
        Ok(())
    }

    pub fn add_guide(&mut self, vertical: bool, position: i32) -> Result<()> {
        let meta = self.check_project().ok_or(PhotoRustError::NoActiveProject)?;
        let limit = if vertical { meta.width } else { meta.height } as i32;
        if !(0..=limit).contains(&position) {
            return Err(PhotoRustError::GuideOutside { position, limit });
        }
        self.push_undo_snapshot("New Guide");
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        active.guides.push(Guide { vertical, position });
        active.mark_dirty();
        Ok(())
    }

    /// Moves guide `index` to `position`, or removes it when there is none.
    pub fn move_guide(&mut self, index: usize, position: Option<i32>) -> Result<()> {
        let active = self.active.as_ref().ok_or(PhotoRustError::NoActiveProject)?;
        let guide = *active.guides.get(index).ok_or(PhotoRustError::NoGuide(index))?;
        let limit = if guide.vertical { active.meta.width } else { active.meta.height } as i32;
        if let Some(position) = position
            && !(0..=limit).contains(&position)
        {
            return Err(PhotoRustError::GuideOutside { position, limit });
        }
        if position == Some(guide.position) {
            return Ok(());
        }
        self.push_undo_snapshot(if position.is_some() { "Move Guide" } else { "Delete Guide" });
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        match position {
            Some(position) => active.guides[index].position = position,
            None => {
                active.guides.remove(index);
            }
        }
        active.mark_dirty();
        Ok(())
    }

    pub fn clear_guides(&mut self) {
        if self.active.as_ref().is_none_or(|a| a.guides.is_empty()) {
            return;
        }
        self.push_undo_snapshot("Clear Guides");
        if let Some(active) = self.active.as_mut() {
            active.guides.clear();
            active.mark_dirty();
        }
    }

    pub fn undo(&mut self) -> bool {
        self.commit_live_preview();
        self.record_frame();
        if let Some(active) = self.active.as_mut()
            && let Some(step) = active.undo_stack.pop()
        {
            let mut now = active.snapshot(step.name);
            now.selection = step.selection.as_ref().map(|_| active.selection.clone());
            active.redo_stack.push(now);
            active.restore(step);
            return true;
        }
        false
    }

    pub fn redo(&mut self) -> bool {
        self.commit_live_preview();
        self.record_frame();
        if let Some(active) = self.active.as_mut()
            && let Some(step) = active.redo_stack.pop()
        {
            let mut now = active.snapshot(step.name);
            now.selection = step.selection.as_ref().map(|_| active.selection.clone());
            active.undo_stack.push(now);
            active.restore(step);
            return true;
        }
        false
    }

    /// Cuts the canvas down to `x0..x1`, `y0..y1`. Layers keep their pixels and shift with it.
    pub(crate) fn crop_now(&mut self, x0: i32, y0: i32, x1: i32, y1: i32) -> Result<()> {
        let active = self.active.as_ref().ok_or(PhotoRustError::NoActiveProject)?;
        let (x0, y0) = (x0.max(0), y0.max(0));
        let (x1, y1) = (x1.min(active.meta.width as i32), y1.min(active.meta.height as i32));
        let (width, height) = ((x1 - x0).max(0) as u32, (y1 - y0).max(0) as u32);
        if width < MIN_CANVAS_DIM || height < MIN_CANVAS_DIM {
            return Err(PhotoRustError::InvalidCanvasSize { width, height });
        }
        self.push_undo_snapshot("Crop");
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        (active.meta.width, active.meta.height) = (width, height);
        for layer in active.layers.iter_mut().chain(&mut active.channels) {
            layer.shift(-x0, -y0);
        }
        active.move_guides(|vertical, p| p - if vertical { x0 } else { y0 });
        active.selection = None;
        active.mark_dirty();
        Ok(())
    }

    /// Resamples the whole document to `width` x `height`.
    /// Removes the color from every layer's pixels. Layers that could put color
    /// back (adjustments, type, effects) have to be flattened first.
    pub(crate) fn convert_to_grayscale_now(&mut self) -> Result<()> {
        let active = self.active.as_ref().ok_or(PhotoRustError::NoActiveProject)?;
        if active.layers.iter().any(|l| l.pixels_locked()) {
            return Err(PhotoRustError::LayerLocked);
        }
        if active.layers.iter().any(|l| l.adjustment.is_some() || l.text.is_some() || l.style != Default::default()) {
            return Err(PhotoRustError::Io(std::io::Error::other("Flatten the image first: adjustment, type and styled layers can add color")));
        }
        self.push_undo_snapshot("Grayscale");
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        for layer in &mut active.layers {
            for p in layer.pixels.as_chunks_mut::<4>().0 {
                let luma = 0.299 * f32::from(p[0]) + 0.587 * f32::from(p[1]) + 0.114 * f32::from(p[2]);
                p[..3].fill(luma.round() as u8);
            }
        }
        active.mark_dirty();
        Ok(())
    }

    pub(crate) fn resize_image_now(&mut self, width: u32, height: u32) -> Result<()> {
        let (old_w, old_h) = self.check_new_size(width, height)?;
        if (width, height) == (old_w, old_h) {
            return Ok(());
        }
        self.push_undo_snapshot("Image Size");
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        let (kx, ky) = (width as f32 / old_w as f32, height as f32 / old_h as f32);
        (active.meta.width, active.meta.height) = (width, height);
        for layer in active.layers.iter_mut().chain(&mut active.channels) {
            layer.resample(kx, ky, width, height);
        }
        active.move_guides(|vertical, p| (p as f32 * if vertical { kx } else { ky }).round() as i32);
        active.selection = None;
        active.mark_dirty();
        Ok(())
    }

    /// Changes the canvas without scaling. `anchor` is the part that stays put:
    /// 0, 1 or 2 across and down. New Background area takes `fill`.
    pub(crate) fn resize_canvas_now(&mut self, width: u32, height: u32, anchor: (u8, u8), fill: [u8; 4]) -> Result<()> {
        let (old_w, old_h) = self.check_new_size(width, height)?;
        if (width, height) == (old_w, old_h) {
            return Ok(());
        }
        self.push_undo_snapshot("Canvas Size");
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        let dx = (width as i32 - old_w as i32) * i32::from(anchor.0) / 2;
        let dy = (height as i32 - old_h as i32) * i32::from(anchor.1) / 2;
        (active.meta.width, active.meta.height) = (width, height);
        for layer in active.layers.iter_mut().chain(&mut active.channels) {
            layer.shift(dx, dy);
            let fill = if layer.background { fill } else { [0; 4] };
            layer.cover(width, height, fill);
        }
        active.move_guides(|vertical, p| p + if vertical { dx } else { dy });
        active.selection = None;
        active.mark_dirty();
        Ok(())
    }

    fn check_new_size(&self, width: u32, height: u32) -> Result<(u32, u32)> {
        let active = self.active.as_ref().ok_or(PhotoRustError::NoActiveProject)?;
        let range = MIN_CANVAS_DIM..=MAX_CANVAS_DIM;
        if !range.contains(&width) || !range.contains(&height) {
            return Err(PhotoRustError::InvalidCanvasSize { width, height });
        }
        Ok((active.meta.width, active.meta.height))
    }

    pub fn set_active_layer(&mut self, idx: usize) {
        if self.active.as_ref().is_some_and(|a| idx != a.active_layer && idx < a.layers.len()) {
            self.commit_live_preview();
            if let Some(active) = self.active.as_mut() {
                active.active_layer = idx;
            }
        }
    }

    pub(crate) fn ensure_unlocked(&self) -> Result<()> {
        match self.active.as_ref().and_then(|a| a.current_layer()) {
            Some(l) if l.locked => Err(PhotoRustError::LayerLocked),
            _ => Ok(()),
        }
    }

    /// Like `ensure_unlocked`, for edits that only change pixels: the Background allows those.
    pub(crate) fn ensure_paintable(&self) -> Result<()> {
        match self.active.as_ref().and_then(|a| a.current_layer()) {
            Some(l) if l.pixels_locked() => Err(PhotoRustError::LayerLocked),
            Some(l) if l.text.is_some() => Err(PhotoRustError::TypeLayer),
            Some(l) if l.is_empty_kind() => Err(PhotoRustError::NoPixels),
            _ => Ok(()),
        }
    }

    /// Forgets the newest undo step, for an edit that turned out to change nothing.
    pub fn discard_undo_step(&mut self) {
        if let Some(active) = self.active.as_mut() {
            active.undo_stack.pop();
        }
    }

    pub fn rasterize_type(&mut self) {
        if self.active.as_ref().and_then(|a| a.current_layer()).is_some_and(|l| l.text.is_some()) {
            self.push_undo_snapshot("Rasterize Type");
            if let Some(layer) = self.active.as_mut().and_then(|a| a.current_layer_mut()) {
                layer.text = None;
            }
        }
    }

    pub fn toggle_lock(&mut self, idx: usize) {
        self.commit_live_preview();
        if let Some(active) = self.active.as_mut()
            && let Some(layer) = active.layers.get_mut(idx)
        {
            layer.locked = !layer.locked;
            layer.background = false;
            active.dirty = true;
        }
    }

    /// Aligns the active layer's content to the canvas: 0 = start, 0.5 = center, 1 = end.
    pub fn align_active_layer(&mut self, x: Option<f32>, y: Option<f32>) -> Result<()> {
        self.ensure_unlocked()?;
        self.push_undo_snapshot("Align");
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        let (cw, ch) = (active.meta.width, active.meta.height);
        if let Some(layer) = active.current_layer_mut() {
            let (x0, y0, x1, y1) = layer.content_bounds();
            let dx = x.map_or(0.0, |f| (cw as f32 - (x1 - x0)) * f - x0);
            let dy = y.map_or(0.0, |f| (ch as f32 - (y1 - y0)) * f - y0);
            layer.translate(dx.round() as i32, dy.round() as i32, cw, ch);
            active.mark_dirty();
        }
        Ok(())
    }

    pub fn set_layer_style(&mut self, idx: usize, style: LayerStyle) -> Result<()> {
        let layer = self.active.as_ref().and_then(|a| a.layers.get(idx));
        if layer.ok_or(PhotoRustError::InvalidLayerIndex(idx))?.locked {
            return Err(PhotoRustError::LayerLocked);
        }
        self.push_undo_snapshot("Layer Style");
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        // Choosing a mode for a group ends Pass Through.
        active.layers[idx].isolated = active.layers[idx].group;
        active.layers[idx].style = style;
        active.mark_dirty();
        Ok(())
    }

    pub fn set_pass_through(&mut self, idx: usize) -> Result<()> {
        let layer = self.active.as_ref().and_then(|a| a.layers.get(idx));
        let layer = layer.ok_or(PhotoRustError::InvalidLayerIndex(idx))?;
        if layer.locked {
            return Err(PhotoRustError::LayerLocked);
        }
        self.push_undo_snapshot("Blend Change");
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        (active.layers[idx].isolated, active.layers[idx].style.blend) = (false, Default::default());
        active.mark_dirty();
        Ok(())
    }

    /// `opacity` from 0 to 1.
    pub fn set_layer_opacity(&mut self, idx: usize, opacity: f32) -> Result<()> {
        let layer = self.active.as_ref().and_then(|a| a.layers.get(idx));
        if layer.ok_or(PhotoRustError::InvalidLayerIndex(idx))?.locked {
            return Err(PhotoRustError::LayerLocked);
        }
        self.push_undo_snapshot("Opacity Change");
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        active.layers[idx].opacity = opacity;
        active.mark_dirty();
        Ok(())
    }

    /// Replaces the visible layers with one layer that looks the same on the canvas.
    pub(crate) fn merge_visible_now(&mut self) -> Result<()> {
        self.merge(false)
    }

    /// Merges the active layer into the one below it.
    pub(crate) fn merge_down_now(&mut self) -> Result<()> {
        let active = self.active.as_ref().ok_or(PhotoRustError::NoActiveProject)?;
        let top = active.active_layer;
        let (Some(below), Some(upper)) = (top.checked_sub(1).and_then(|i| active.layers.get(i)), active.layers.get(top))
        else {
            return Ok(());
        };
        if below.is_empty_kind() || upper.group {
            return Err(PhotoRustError::NoPixels);
        }
        if below.pixels_locked() || upper.pixels_locked() {
            return Err(PhotoRustError::LayerLocked);
        }
        if !below.visible || !upper.visible {
            return Ok(());
        }
        let (name, locked, background) = (below.name.clone(), below.locked, below.background);
        self.push_undo_snapshot("Merge Down");
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        let (w, h) = (active.meta.width, active.meta.height);
        let mut merged = Layer::new_transparent(active.next_layer_id(), name, w, h);
        merged.pixels = composite_layers(w, h, &active.layers[top - 1..=top]);
        (merged.locked, merged.background) = (locked, background);
        merged.parent = active.layers[top - 1].parent.clone();
        merged.clipped = active.layers[top - 1].clipped;
        active.layers.splice(top - 1..=top, [merged]);
        active.active_layer = top - 1;
        active.mark_dirty();
        Ok(())
    }

    /// Merges everything into one background layer; hidden layers are discarded.
    pub(crate) fn flatten_now(&mut self) -> Result<()> {
        self.merge(true)
    }

    fn merge(&mut self, flatten: bool) -> Result<()> {
        let active = self.active.as_ref().ok_or(PhotoRustError::NoActiveProject)?;
        if active.layers.iter().any(|l| l.pixels_locked() && (flatten || l.visible)) {
            return Err(PhotoRustError::LayerLocked);
        }
        let Some(lowest) = active.layers.iter().position(|l| l.visible) else {
            return Ok(());
        };
        self.push_undo_snapshot("Merge Layers");
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        let (w, h) = (active.meta.width, active.meta.height);
        let name = if flatten { "Background".to_string() } else { active.layers[lowest].name.clone() };
        let mut merged = Layer::new_transparent(active.next_layer_id(), name, w, h);
        merged.pixels = composite_layers(w, h, &active.layers);
        let keep: Vec<bool> = active.layers.iter().map(|l| !flatten && !crate::canvas::effective(&active.layers, l).0).collect();
        let mut keep = keep.into_iter();
        active.layers.retain(|_| keep.next() == Some(true));
        let at = if flatten { 0 } else { lowest.min(active.layers.len()) };
        active.layers.insert(at, merged);
        active.active_layer = at;
        active.mark_dirty();
        Ok(())
    }

    pub(crate) fn add_layer_now(&mut self, name: Option<String>) -> Result<usize> {
        self.push_undo_snapshot("New Layer");
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        let id = active.next_layer_id();
        let layer_name = name.unwrap_or_else(|| format!("Layer {}", active.layers.len()));
        let layer = Layer::new_transparent(id, layer_name, active.meta.width, active.meta.height);
        let (insert_at, parent) = active.insertion_point();
        let mut layer = layer;
        layer.parent = parent;
        active.layers.insert(insert_at, layer);
        active.active_layer = insert_at;
        active.mark_dirty();
        Ok(insert_at)
    }

    pub(crate) fn duplicate_active_layer_now(&mut self) -> Result<usize> {
        self.push_undo_snapshot("Duplicate Layer");
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        let src = active
            .layers
            .get(active.active_layer)
            .cloned()
            .ok_or(PhotoRustError::InvalidLayerIndex(active.active_layer))?;
        let mut copy = src;
        copy.id = active.next_layer_id();
        copy.locked = false;
        copy.background = false;
        copy.name = format!("{} Copy", copy.name);
        let insert_at = active.active_layer + 1;
        active.layers.insert(insert_at, copy);
        active.active_layer = insert_at;
        active.mark_dirty();
        Ok(insert_at)
    }

    pub fn delete_active_layer(&mut self) -> Result<()> {
        self.ensure_unlocked()?;
        let len = self
            .active
            .as_ref()
            .ok_or(PhotoRustError::NoActiveProject)?
            .layers
            .len();
        if len <= 1 || self.active.as_ref().is_some_and(|a| a.block_len(a.active_layer) >= len) {
            return Err(PhotoRustError::CannotDeleteLastLayer);
        }
        self.push_undo_snapshot("Delete Layer");
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        let removed = active.layers.remove(active.active_layer);
        if removed.group {
            // Members sit directly below their header.
            while active.active_layer > 0
                && active.layers[active.active_layer - 1].parent.as_deref() == Some(removed.id.as_str())
            {
                active.active_layer -= 1;
                active.layers.remove(active.active_layer);
            }
        }
        if active.active_layer >= active.layers.len() {
            active.active_layer = active.layers.len().saturating_sub(1);
        }
        active.mark_dirty();
        Ok(())
    }

    pub fn move_layer(&mut self, from: usize, to: usize) -> Result<()> {
        let len = self
            .active
            .as_ref()
            .ok_or(PhotoRustError::NoActiveProject)?
            .layers
            .len();
        if from >= len || to >= len {
            return Err(PhotoRustError::InvalidLayerIndex(from.max(to)));
        }
        if from == to {
            return Ok(());
        }
        self.push_undo_snapshot("Layer Order");
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        active.move_block(from, to);
        active.mark_dirty();
        Ok(())
    }

    pub fn apply_adjustments(&mut self, adj: &Adjustments) -> Result<()> {
        self.ensure_paintable()?;
        if adj.is_neutral() {
            return Ok(());
        }
        self.push_undo_snapshot("Adjustment");
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        if let Some(layer) = active.current_layer_mut() {
            layer.apply_adjustments(adj);
            active.clip_to_selection(None);
            active.mark_dirty();
        }
        Ok(())
    }

    pub fn apply_blur(&mut self, radius: u32) -> Result<()> {
        self.ensure_paintable()?;
        self.push_undo_snapshot("Blur");
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        if let Some(layer) = active.current_layer_mut() {
            layer.box_blur(radius);
            active.clip_to_selection(None);
            active.mark_dirty();
        }
        Ok(())
    }

    /// Applies a filter to the active layer, inside the selection if there is one.
    /// The active layer's size and its pixels before and after the last edit,
    /// if that edit changed nothing but those pixels.
    pub fn fade_source(&self) -> Option<FadeSource> {
        let active = self.active.as_ref()?;
        let step = active.undo_stack.last()?;
        let now = active.layers.get(active.active_layer)?;
        let old = step.layers.get(active.active_layer)?;
        let same = step.layers.len() == active.layers.len()
            && (&old.id, old.width, old.height, old.x, old.y) == (&now.id, now.width, now.height, now.x, now.y);
        (same && !now.pixels_locked() && old.pixels != now.pixels)
            .then(|| FadeSource { size: (now.width, now.height), before: old.pixels.clone(), after: now.pixels.clone() })
    }

    pub fn fade(&mut self, opacity: f32, mode: crate::style::BlendMode) -> Result<()> {
        let FadeSource { size, before, after } = self.fade_source().ok_or(PhotoRustError::NothingToFade)?;
        let pixels = crate::fade::faded(size, &before, &after, opacity, mode);
        self.push_undo_snapshot("Fade");
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        if let Some(layer) = active.current_layer_mut() {
            layer.pixels = pixels;
            active.mark_dirty();
        }
        Ok(())
    }

    pub(crate) fn apply_filter_now(&mut self, filter: crate::filters::Filter) -> Result<()> {
        self.ensure_paintable()?;
        self.push_undo_snapshot("Filter");
        if filter.in_filter_menu() {
            self.last_filter = Some(filter);
        }
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        if let Some(layer) = active.current_layer_mut() {
            filter.apply(layer);
            active.clip_to_selection(None);
            active.mark_dirty();
        }
        Ok(())
    }

    pub(crate) fn brush_adjust_now(&mut self, mask: &crate::brush_mask::BrushMask) -> Result<()> {
        self.ensure_paintable()?;
        self.push_undo_snapshot("Camera Raw Brush");
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        if let Some(layer) = active.current_layer_mut() {
            mask.apply(layer);
            active.clip_to_selection(None);
            active.mark_dirty();
        }
        Ok(())
    }

    /// Shows `filter` on layer `idx`, starting from `original` and without an undo step.
    /// `None` puts the original back.
    pub fn preview_filter(&mut self, idx: usize, original: &[u8], filter: Option<crate::filters::Filter>) {
        let Some(active) = self.active.as_mut() else {
            return;
        };
        let selection = active.selection.clone();
        let Some(layer) = active.layers.get_mut(idx).filter(|l| l.pixels.len() == original.len()) else {
            return;
        };
        layer.pixels.copy_from_slice(original);
        if let Some(filter) = filter {
            let before = layer.clone();
            filter.apply(layer);
            if let Some(sel) = selection {
                sel.keep_outside(layer, &before, (i32::MIN, i32::MIN, i32::MAX, i32::MAX));
            }
        }
        active.mark_dirty();
    }

    /// Turns the whole image. The selection is dropped.
    pub(crate) fn rotate_canvas_now(&mut self, turn: crate::filters::Turn) -> Result<()> {
        let active = self.active.as_ref().ok_or(PhotoRustError::NoActiveProject)?;
        if active.layers.iter().any(|l| l.pixels_locked()) {
            return Err(PhotoRustError::LayerLocked);
        }
        self.push_move_snapshot("Rotate Canvas");
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        let size = (active.meta.width, active.meta.height);
        for layer in active.layers.iter_mut().chain(&mut active.channels) {
            crate::filters::rotate_layer(layer, turn, size);
        }
        if turn != crate::filters::Turn::Half {
            (active.meta.width, active.meta.height) = (size.1, size.0);
        }
        active.selection = None;
        active.mark_dirty();
        Ok(())
    }

    /// Applies live adjustment & blur preview non-destructively onto the active layer.
    pub fn update_live_preview(&mut self, adj: &Adjustments, blur_radius: u32) {
        let Some(active) = self.active.as_mut() else {
            return;
        };
        let layer_idx = active.active_layer;
        if active.layers.get(layer_idx).is_some_and(|l| l.pixels_locked() || l.text.is_some()) {
            return;
        }
        if let Some((saved_idx, _)) = &active.preview_original
            && *saved_idx != layer_idx
        {
            // Switched active layer: restore previous first
            if let Some((prev_idx, prev_pixels)) = active.preview_original.take()
                && let Some(prev_layer) = active.layers.get_mut(prev_idx)
            {
                prev_layer.pixels = prev_pixels;
            }
        }

        if adj.is_neutral() && blur_radius == 0 {
            if let Some((prev_idx, prev_pixels)) = active.preview_original.take()
                && let Some(prev_layer) = active.layers.get_mut(prev_idx)
            {
                prev_layer.pixels = prev_pixels;
                active.composite_dirty = true;
            }
            return;
        }

        if active.preview_original.is_none()
            && let Some(layer) = active.layers.get(layer_idx)
        {
            active.preview_original = Some((layer_idx, layer.pixels.clone()));
        }

        if let Some((_, original_pixels)) = &active.preview_original
            && let Some(layer) = active.layers.get_mut(layer_idx)
        {
            layer.pixels.clone_from(original_pixels);
            if !adj.is_neutral() {
                layer.apply_adjustments(adj);
            }
            if blur_radius > 0 {
                layer.box_blur(blur_radius);
            }
            if let Some(sel) = active.selection.clone() {
                let mut before = layer.clone();
                before.pixels.clone_from(original_pixels);
                sel.keep_outside(layer, &before, (i32::MIN, i32::MIN, i32::MAX, i32::MAX));
            }
            active.composite_dirty = true;
        }
    }

    /// Commits the current live preview as an undoable edit.
    pub fn commit_live_preview(&mut self) {
        let max_steps = self.config.max_undo_steps.max(1);
        let Some(active) = self.active.as_mut() else {
            return;
        };
        if let Some((saved_idx, original_pixels)) = active.preview_original.take() {
            let mut step = active.snapshot("Adjustment");
            if let Some(layer) = step.layers.get_mut(saved_idx) {
                layer.pixels = original_pixels;
            }
            active.undo_stack.push(step);
            if active.undo_stack.len() > max_steps {
                active.undo_stack.remove(0);
            }
            active.redo_stack.clear();
            active.dirty = true;
            active.composite_dirty = true;
        }
    }

    /// Discards the current live preview and restores the original active layer pixels.
    pub fn cancel_live_preview(&mut self) {
        let Some(active) = self.active.as_mut() else {
            return;
        };
        if let Some((saved_idx, original_pixels)) = active.preview_original.take()
            && let Some(layer) = active.layers.get_mut(saved_idx)
        {
            layer.pixels = original_pixels;
            active.composite_dirty = true;
        }
    }

    pub(crate) fn flip_active_layer_horizontal_now(&mut self) -> Result<()> {
        self.ensure_unlocked()?;
        self.push_undo_snapshot("Flip Horizontal");
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        if let Some(layer) = active.current_layer_mut() {
            layer.flip_horizontal();
            active.mark_dirty();
        }
        Ok(())
    }

    pub(crate) fn flip_active_layer_vertical_now(&mut self) -> Result<()> {
        self.ensure_unlocked()?;
        self.push_undo_snapshot("Flip Vertical");
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        if let Some(layer) = active.current_layer_mut() {
            layer.flip_vertical();
            active.mark_dirty();
        }
        Ok(())
    }

    pub fn clear_active_layer(&mut self) -> Result<()> {
        self.ensure_paintable()?;
        self.push_undo_snapshot("Clear");
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        if let Some(layer) = active.current_layer_mut() {
            layer.clear([0, 0, 0, 0]);
            active.clip_to_selection(None);
            active.mark_dirty();
        }
        Ok(())
    }

    pub(crate) fn fill_active_layer_now(&mut self, color: [u8; 4]) -> Result<()> {
        self.ensure_paintable()?;
        self.push_undo_snapshot("Fill");
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        let (cw, ch) = (active.meta.width, active.meta.height);
        if let Some(layer) = active.current_layer_mut() {
            layer.fill_canvas(color, cw, ch);
            active.clip_to_selection(None);
            active.mark_dirty();
        }
        Ok(())
    }

    /// Edit > Fill: the color over the selection with a blend mode and opacity.
    pub(crate) fn fill_with_now(&mut self, color: [u8; 3], opacity: f32, mode: crate::style::BlendMode, preserve: bool) -> Result<()> {
        self.ensure_paintable()?;
        self.push_undo_snapshot("Fill");
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        let (cw, ch) = (active.meta.width, active.meta.height);
        let Some(before) = active.current_layer().cloned() else { return Ok(()) };
        if let Some(layer) = active.current_layer_mut() {
            let mut filled = layer.clone();
            filled.fill_canvas([color[0], color[1], color[2], 255], cw, ch);
            layer.pixels = crate::fade::faded((layer.width, layer.height), &before.pixels, &filled.pixels, opacity, mode);
            if preserve {
                for (new, old) in layer.pixels.chunks_exact_mut(4).zip(before.pixels.chunks_exact(4)) {
                    new[3] = old[3];
                }
            }
            active.clip_to_selection(None);
            active.mark_dirty();
        }
        Ok(())
    }

    pub fn import_image_as_layer(&mut self, path: &Path) -> Result<usize> {
        let loaded = image::open(path)?.to_rgba8();
        let (cw, ch) = match &self.active {
            Some(a) => (a.meta.width, a.meta.height),
            None => return Err(PhotoRustError::NoActiveProject),
        };
        self.push_undo_snapshot("Place");
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;

        // Keep the image at full size, centered; what overhangs the canvas is hidden, not cut.
        let (w, h) = loaded.dimensions();
        let mut layer = Layer::new_transparent(
            active.next_layer_id(),
            path.file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Imported")
                .to_string(),
            w,
            h,
        );
        layer.pixels = loaded.into_raw();
        layer.x = (cw as i32 - w as i32) / 2;
        layer.y = (ch as i32 - h as i32) / 2;
        layer.fit_to_canvas(cw, ch);

        let insert_at = (active.active_layer + 1).min(active.layers.len());
        active.layers.insert(insert_at, layer);
        active.active_layer = insert_at;
        active.mark_dirty();
        Ok(insert_at)
    }

    /// Puts an RGBA8 image on a new layer above the active one, centered on the canvas.
    pub fn paste_as_layer(&mut self, w: u32, h: u32, rgba: &[u8]) -> Result<()> {
        self.paste_as_layer_at(w, h, rgba, None)
    }

    /// As `paste_as_layer`, with the image's top left corner at `at`.
    pub fn paste_as_layer_at(&mut self, w: u32, h: u32, rgba: &[u8], at: Option<(i32, i32)>) -> Result<()> {
        if w == 0 || h == 0 || rgba.len() != w as usize * h as usize * 4 {
            return Err(PhotoRustError::InvalidCanvasSize { width: w, height: h });
        }
        self.push_undo_snapshot("Paste");
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        let (cw, ch) = (active.meta.width, active.meta.height);
        let name = format!("Layer {}", active.layers.len());
        let mut layer = Layer::new_transparent(active.next_layer_id(), name, w, h);
        layer.pixels = rgba.to_vec();
        (layer.x, layer.y) = at.unwrap_or(((cw as i32 - w as i32) / 2, (ch as i32 - h as i32) / 2));
        layer.fit_to_canvas(cw, ch);
        let (insert_at, parent) = active.insertion_point();
        layer.parent = parent;
        active.layers.insert(insert_at, layer);
        active.active_layer = insert_at;
        active.mark_dirty();
        Ok(())
    }

    pub fn export_flattened(&mut self, path: &Path) -> Result<()> {
        self.export_with_quality(path, 75)
    }

    /// `quality` from 1 to 100 applies to JPEG only.
    pub fn export_with_quality(&mut self, path: &Path, quality: u8) -> Result<()> {
        self.export_with_options(path, quality, false)
    }

    /// As `export_with_quality`; `progressive` also applies to JPEG only.
    pub fn export_with_options(&mut self, path: &Path, quality: u8, progressive: bool) -> Result<()> {
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        let w = active.meta.width;
        let h = active.meta.height;
        let pixels = active.composite().to_vec();
        if path.extension().is_some_and(|x| x.eq_ignore_ascii_case("psd")) {
            std::fs::write(path, crate::psd::write(w, h, &active.layers, &pixels))?;
            return Ok(());
        }
        let img = RgbaImage::from_raw(w, h, pixels)
            .ok_or(PhotoRustError::InvalidCanvasSize { width: w, height: h })?;

        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("png")
            .to_lowercase();

        if ext == "jpg" || ext == "jpeg" {
            // JPEG has no transparency: blend onto white.
            let rgb = image::RgbImage::from_fn(w, h, |x, y| {
                let [r, g, b, a] = img.get_pixel(x, y).0;
                let over = |c: u8| ((c as u32 * a as u32 + 255 * (255 - a as u32) + 127) / 255) as u8;
                image::Rgb([over(r), over(g), over(b)])
            });
            if progressive {
                let (Ok(w), Ok(h)) = (u16::try_from(w), u16::try_from(h)) else {
                    return Err(PhotoRustError::InvalidCanvasSize { width: w, height: h });
                };
                let mut encoder = jpeg_encoder::Encoder::new_file(path, quality.clamp(1, 100)).map_err(std::io::Error::other)?;
                encoder.set_progressive(true);
                encoder.encode(rgb.as_raw(), w, h, jpeg_encoder::ColorType::Rgb).map_err(std::io::Error::other)?;
                return Ok(());
            }
            let file = std::io::BufWriter::new(std::fs::File::create(path)?);
            rgb.write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(file, quality.clamp(1, 100)))?;
        } else {
            let format = match ext.as_str() {
                "webp" => ImageFormat::WebP,
                "tif" | "tiff" => ImageFormat::Tiff,
                "bmp" => ImageFormat::Bmp,
                "gif" => ImageFormat::Gif,
                _ => ImageFormat::Png,
            };
            img.save_with_format(path, format)?;
        }
        Ok(())
    }
}

/// A counter past every `layer-N` in use, so that no id is handed out twice.
fn next_counter(layers: &[Layer]) -> usize {
    layers.iter().filter_map(|l| l.id.strip_prefix("layer-")?.parse::<usize>().ok()).max().map_or(layers.len(), |n| n + 1)
}

fn generate_id(prefix: &str) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{prefix}-{nanos:x}")
}

fn no_timelapse() -> PhotoRustError {
    PhotoRustError::Timelapse("No timelapse has been started".to_string())
}
