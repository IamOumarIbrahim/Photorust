use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc::{self, Receiver};
use std::thread;

use chrono::Local;
use eframe::egui::{
    self, Color32, ColorImage, CursorIcon, Pos2, Rect, RichText, Sense, Stroke, TextureHandle,
    TextureOptions, Vec2, ViewportCommand,
};

use crate::canvas::{Adjustments, CanvasSpec, DirtyRect, Layer, ToolKind, default_presets, snap_delta};
use crate::config::LayoutConfig;
use crate::engine::RustEngine;
use crate::projects::ProjectMeta;

const SNAP_PX: f32 = 8.0;
const RULER_PX: f32 = 34.0;

/// Resizes `start` by dragging a corner. The opposite corner stays fixed.
/// `snap` is (canvas width, canvas height, reach).
fn resize_rect(
    start: (f32, f32, f32, f32),
    handle: TransformHandle,
    (dx, dy): (f32, f32),
    keep_ratio: bool,
    snap: Option<(f32, f32, f32)>,
) -> (f32, f32, f32, f32) {
    let (x0, y0, x1, y1) = start;
    let left = matches!(handle, TransformHandle::TopLeft | TransformHandle::BottomLeft);
    let top = matches!(handle, TransformHandle::TopLeft | TransformHandle::TopRight);
    let (ax, mut x) = if left { (x1, x0 + dx) } else { (x0, x1 + dx) };
    let (ay, mut y) = if top { (y1, y0 + dy) } else { (y0, y1 + dy) };
    let (mut snapped_x, mut snapped_y) = (false, false);
    if let Some((cw, ch, reach)) = snap {
        let (sx, sy) = (snap_delta(x, x, cw, reach), snap_delta(y, y, ch, reach));
        (snapped_x, snapped_y) = (sx != 0.0, sy != 0.0);
        (x, y) = (x + sx, y + sy);
    }
    let mut w = if left { ax - x } else { x - ax }.max(4.0);
    let mut h = if top { ay - y } else { y - ay }.max(4.0);
    if keep_ratio {
        let (ow, oh) = ((x1 - x0).max(1.0), (y1 - y0).max(1.0));
        let (kx, ky) = (w / ow, h / oh);
        let k = match (snapped_x, snapped_y) {
            (true, false) => kx,
            (false, true) => ky,
            _ => kx.max(ky),
        };
        (w, h) = (ow * k, oh * k);
    }
    let (nx0, nx1) = if left { (ax - w, ax) } else { (ax, ax + w) };
    let (ny0, ny1) = if top { (ay - h, ay) } else { (ay, ay + h) };
    (nx0, ny0, nx1, ny1)
}

#[derive(Clone, Copy)]
enum Icon {
    Home,
    Eye(bool),
    Lock(bool),
    Plus,
    Trash,
    Duplicate,
    Clear,
    /// (vertical axis, 0 = start, 0.5 = center, 1 = end)
    Align(bool, f32),
}

/// Small original line icons.
fn draw_icon(p: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    let c = rect.center();
    let at = |x: f32, y: f32| c + Vec2::new(x, y);
    let pen = Stroke::new(1.5_f32, color);
    let line = |a: Pos2, b: Pos2| {
        p.line_segment([a, b], pen);
    };
    let boxed = |a: Pos2, b: Pos2| {
        p.rect_stroke(Rect::from_two_pos(a, b), 1.0, pen, egui::StrokeKind::Middle);
    };
    match icon {
        Icon::Home => {
            line(at(-8.0, 0.0), at(0.0, -7.0));
            line(at(0.0, -7.0), at(8.0, 0.0));
            boxed(at(-5.0, 0.0), at(5.0, 7.0));
        }
        Icon::Eye(open) => {
            if open {
                p.add(egui::epaint::EllipseShape::stroke(c, Vec2::new(8.0, 5.0), pen));
                p.circle_filled(c, 2.0, color);
            } else {
                boxed(at(-6.0, -6.0), at(6.0, 6.0));
            }
        }
        Icon::Lock(on) => {
            if on {
                p.rect_filled(Rect::from_two_pos(at(-6.0, -1.0), at(6.0, 8.0)), 1.0, color);
            } else {
                boxed(at(-6.0, -1.0), at(6.0, 8.0));
            }
            let right = if on { -1.0 } else { -5.0 };
            line(at(-3.5, -1.0), at(-3.5, -7.0));
            line(at(-3.5, -7.0), at(3.5, -7.0));
            line(at(3.5, -7.0), at(3.5, right));
        }
        Icon::Plus => {
            boxed(at(-7.0, -7.0), at(7.0, 7.0));
            line(at(-4.0, 0.0), at(4.0, 0.0));
            line(at(0.0, -4.0), at(0.0, 4.0));
        }
        Icon::Trash => {
            line(at(-7.0, -5.0), at(7.0, -5.0));
            line(at(-2.5, -8.0), at(2.5, -8.0));
            boxed(at(-5.0, -5.0), at(5.0, 8.0));
        }
        Icon::Duplicate => {
            boxed(at(-7.0, -7.0), at(3.0, 3.0));
            boxed(at(-3.0, -3.0), at(7.0, 7.0));
        }
        Icon::Clear => {
            boxed(at(-7.0, -7.0), at(7.0, 7.0));
            line(at(-7.0, 7.0), at(7.0, -7.0));
        }
        Icon::Align(vertical, f) => {
            // `u` runs along the aligned axis, `v` across it.
            let pt = |u: f32, v: f32| if vertical { at(v, u) } else { at(u, v) };
            let guide = -8.0 + 16.0 * f;
            line(pt(guide, -8.0), pt(guide, 8.0));
            for (len, v) in [(12.0, -4.0), (7.0, 4.0)] {
                let start = -8.0 + (16.0 - len) * f;
                boxed(pt(start, v - 2.0), pt(start + len, v + 2.0));
            }
        }
    }
}

fn icon_button(ui: &mut egui::Ui, icon: Icon, tip: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(tip);
    if resp.hovered() {
        ui.painter().rect_filled(rect, 3.0, ui.visuals().widgets.hovered.bg_fill);
    }
    draw_icon(ui.painter(), rect, icon, ui.visuals().text_color());
    resp
}

/// Whether `p` is on the outline of `r`, within a few pixels.
fn on_outline(r: Rect, p: Pos2) -> bool {
    r.expand(6.0).contains(p) && !r.shrink(6.0).contains(p)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Screen {
    Projects,
    CanvasPicker,
    Editor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ColorTab {
    Color,
    Swatches,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FileDialogKind {
    Import,
    Export,
}

#[derive(Debug)]
struct FileDialogResult {
    kind: FileDialogKind,
    path: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AfterClose {
    Projects,
    NewProject,
    Exit,
}

#[derive(Debug, Clone)]
enum Dialog {
    None,
    ConfirmCloseProject { then: AfterClose },
    SavePrompt { then: AfterClose },
    ConfirmCloseApp,
    DeleteProject { id: String, name: String },
    RenameProject { id: String, name: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TransformHandle {
    Move,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

#[derive(Debug, Clone)]
struct TransformState {
    layer_idx: usize,
    src: Layer,
    src_rect: (f32, f32, f32, f32),
    dst_rect: (f32, f32, f32, f32),
    dragging: Option<TransformHandle>,
    drag_start_canvas: Pos2,
    drag_start_dst: (f32, f32, f32, f32),
}

pub struct PhotoRustApp {
    engine: RustEngine,
    screen: Screen,
    layout: LayoutConfig,
    apply_layout_widths_frames: u8,
    projects_cache: Vec<ProjectMeta>,
    search_query: String,

    // Status feedback
    status_message: String,
    status_is_error: bool,
    last_saved_label: Option<String>,

    // Canvas creation screen state
    new_name: String,
    new_width: u32,
    new_height: u32,
    new_bg_rgb: [u8; 3],
    new_bg_transparent: bool,
    canvas_error: Option<String>,

    // Editor state (Photoshop FG/BG defaults: Black / White)
    tool: ToolKind,
    last_paint_tool: ToolKind,
    last_shape_tool: ToolKind,
    fg_color: [u8; 4],
    bg_color: [u8; 4],
    editing_bg_swatch: bool,
    color_tab: ColorTab,
    brush_size: f32,
    brush_opacity: f32,
    brush_hardness: f32,
    fill_tolerance: u8,
    shape_filled: bool,
    show_transform_controls: bool,
    adjustments: Adjustments,
    blur_radius: u32,
    zoom: f32,
    pan: Vec2,
    canvas_texture: Option<TextureHandle>,
    force_full_upload: bool,
    last_paint_pos: Option<Pos2>,
    shape_start: Option<Pos2>,
    shape_current: Option<Pos2>,
    is_painting: bool,
    move_dragging: Option<(usize, Layer, Pos2, (f32, f32, f32, f32))>,
    transform: Option<TransformState>,
    editing_layer_name: Option<(usize, String)>,

    // Right panel collapsible states (matching Photoshop's 3-panel dock)
    show_color_dock: bool,
    show_adjustments_dock: bool,

    // Hover flyout menus for grouped tool icons
    paint_menu_open: bool,
    shapes_menu_open: bool,

    // Async native file explorer dialog
    file_dialog_rx: Option<Receiver<FileDialogResult>>,

    #[cfg(test)]
    canvas_rect: Rect,
    #[cfg(test)]
    row_rects: Vec<Rect>,

    space_panning: bool,
    auto_select: bool,
    thumbs: std::collections::HashMap<String, TextureHandle>,
    thumbs_stale: bool,
    /// Layer row being dragged.
    drag_layer: Option<usize>,
    /// A V press was seen. A V release without one means the toolkit swallowed Ctrl+V.
    v_down: bool,
    /// Kept alive so that copied images stay available to other programs.
    clipboard: Option<arboard::Clipboard>,

    // Dialog / shutdown state
    dialog: Dialog,
    allow_close: bool,
}

impl PhotoRustApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let engine = RustEngine::with_defaults();
        let layout = engine.config_store.read_layout_config().unwrap_or_default();
        let projects_cache = engine.projects.read_projects_list().unwrap_or_default();

        // Disable egui's built-in Ctrl+Plus / Ctrl+Minus GUI scaling so Ctrl+/- zooms ONLY the canvas!
        cc.egui_ctx.options_mut(|o| {
            o.zoom_with_keyboard = false;
        });
        apply_photoshop_theme(&cc.egui_ctx, layout.dark_mode);

        let default_size = engine.config.default_brush_size.max(1.0);
        let default_width = engine.config.default_width;
        let default_height = engine.config.default_height;
        let default_bg = engine.config.default_background;
        let default_zoom = layout.default_zoom.clamp(0.1, 16.0);

        Self {
            engine,
            screen: Screen::Projects,
            layout,
            apply_layout_widths_frames: 2,
            projects_cache,
            search_query: String::new(),
            status_message: "Ready".to_string(),
            status_is_error: false,
            last_saved_label: None,
            new_name: "Untitled Project".to_string(),
            new_width: default_width,
            new_height: default_height,
            new_bg_rgb: [default_bg[0], default_bg[1], default_bg[2]],
            new_bg_transparent: default_bg[3] == 0,
            canvas_error: None,
            tool: ToolKind::Brush,
            last_paint_tool: ToolKind::Brush,
            last_shape_tool: ToolKind::Rect,
            fg_color: [0, 0, 0, 255],
            bg_color: [255, 255, 255, 255],
            editing_bg_swatch: false,
            color_tab: ColorTab::Color,
            brush_size: default_size,
            brush_opacity: 1.0,
            brush_hardness: 0.7,
            fill_tolerance: 18,
            shape_filled: false,
            show_transform_controls: false,
            adjustments: Adjustments::default(),
            blur_radius: 0,
            zoom: default_zoom,
            pan: Vec2::ZERO,
            canvas_texture: None,
            force_full_upload: true,
            last_paint_pos: None,
            shape_start: None,
            shape_current: None,
            is_painting: false,
            move_dragging: None,
            transform: None,
            editing_layer_name: None,
            show_color_dock: false,
            show_adjustments_dock: false,
            paint_menu_open: false,
            shapes_menu_open: false,
            file_dialog_rx: None,
            #[cfg(test)]
            canvas_rect: Rect::NOTHING,
            #[cfg(test)]
            row_rects: Vec::new(),
            space_panning: false,
            auto_select: false,
            thumbs: Default::default(),
            thumbs_stale: true,
            drag_layer: None,
            v_down: false,
            clipboard: None,
            dialog: Dialog::None,
            allow_close: false,
        }
    }

    fn set_status(&mut self, msg: impl Into<String>, is_error: bool) {
        self.status_message = msg.into();
        self.status_is_error = is_error;
    }

    fn select_tool(&mut self, tool: ToolKind) {
        self.tool = tool;
        match tool {
            ToolKind::Brush | ToolKind::Eraser => self.last_paint_tool = tool,
            ToolKind::Rect | ToolKind::Ellipse => self.last_shape_tool = tool,
            _ => {}
        }
    }

    fn swap_fg_bg(&mut self) {
        std::mem::swap(&mut self.fg_color, &mut self.bg_color);
        self.set_status("Swapped foreground / background colors (X)", false);
    }

    fn reset_fg_bg(&mut self) {
        self.fg_color = [0, 0, 0, 255];
        self.bg_color = [255, 255, 255, 255];
        self.set_status("Reset colors to Black / White (D)", false);
    }

    fn begin_transform(&mut self) {
        if self.transform.is_some() {
            return;
        }
        self.engine.commit_live_preview();
        let Some(active) = self.engine.active.as_ref() else {
            return;
        };
        let layer_idx = active.active_layer;
        let Some(layer) = active.layers.get(layer_idx) else {
            return;
        };
        if layer.locked {
            self.set_status("The layer is locked", true);
            return;
        }
        let bounds = layer.content_bounds();
        self.transform = Some(TransformState {
            layer_idx,
            src: layer.clone(),
            src_rect: bounds,
            dst_rect: bounds,
            dragging: None,
            drag_start_canvas: Pos2::ZERO,
            drag_start_dst: bounds,
        });
        self.set_status("Free Transform — drag corners/body, Enter to apply, Esc to cancel", false);
    }

    fn commit_transform(&mut self) {
        let Some(tr) = self.transform.take() else {
            return;
        };
        // Restore the original first, so the undo step holds the untransformed layer.
        if let Some(active) = self.engine.active.as_mut()
            && let Some(layer) = active.layers.get_mut(tr.layer_idx)
        {
            *layer = tr.src.clone();
        }
        if tr.dst_rect != tr.src_rect {
            self.engine.push_undo_snapshot();
        }
        if let Some(active) = self.engine.active.as_mut()
            && let Some(layer) = active.layers.get_mut(tr.layer_idx)
        {
            if tr.dst_rect != tr.src_rect {
                let (cw, ch) = (active.meta.width, active.meta.height);
                layer.transform_from(&tr.src, tr.src_rect, tr.dst_rect, cw, ch);
            }
            active.mark_dirty();
            self.force_full_upload = true;
        }
        self.set_status("Transform applied", false);
    }

    fn cancel_transform(&mut self) {
        let Some(tr) = self.transform.take() else {
            return;
        };
        if let Some(active) = self.engine.active.as_mut()
            && let Some(layer) = active.layers.get_mut(tr.layer_idx)
        {
            *layer = tr.src;
            active.composite_dirty = true;
            self.force_full_upload = true;
        }
        self.set_status("Transform cancelled", false);
    }

    fn new_project(&mut self) {
        self.canvas_error = None;
        if self.engine.active.is_some() {
            self.dialog = Dialog::ConfirmCloseProject { then: AfterClose::NewProject };
        } else {
            self.screen = Screen::CanvasPicker;
        }
    }

    fn clipboard(&mut self) -> Result<&mut arboard::Clipboard, arboard::Error> {
        if self.clipboard.is_none() {
            self.clipboard = Some(arboard::Clipboard::new()?);
        }
        self.clipboard.as_mut().ok_or(arboard::Error::ClipboardNotSupported)
    }

    fn copy_layer(&mut self) {
        let Some(layer) = self.engine.active.as_ref().and_then(|a| a.current_layer()) else {
            return;
        };
        if layer.pixels.chunks_exact(4).all(|p| p[3] == 0) {
            self.set_status("Nothing to copy: the layer is empty", true);
            return;
        }
        let (x0, y0, x1, y1) = layer.content_bounds();
        let mut crop = layer.clone();
        crop.reframe(x0 as i32, y0 as i32, x1 as i32, y1 as i32);
        let image = arboard::ImageData {
            width: crop.width as usize,
            height: crop.height as usize,
            bytes: crop.pixels.into(),
        };
        match self.clipboard().and_then(|c| c.set_image(image)) {
            Ok(()) => self.set_status("Copied layer", false),
            Err(e) => self.set_status(format!("Copy failed: {e}"), true),
        }
    }

    /// Pastes a clipboard image, or an image file copied in the file manager, onto the active layer.
    fn paste_clipboard(&mut self) {
        let clip = match self.clipboard() {
            Ok(c) => c,
            Err(e) => return self.set_status(format!("Paste failed: {e}"), true),
        };
        let image = match clip.get_image() {
            Ok(i) => Some((i.width as u32, i.height as u32, i.bytes.into_owned())),
            Err(_) => clip
                .get()
                .file_list()
                .ok()
                .and_then(|files| files.into_iter().find_map(|f| image::open(f).ok()))
                .map(|i| i.to_rgba8())
                .map(|i| (i.width(), i.height(), i.into_raw())),
        };
        let Some((w, h, rgba)) = image else {
            return self.set_status("Paste: no image on the clipboard", true);
        };
        match self.engine.paste_onto_active(w, h, &rgba) {
            Ok(()) => {
                self.force_full_upload = true;
                self.set_status(format!("Pasted {w}×{h} image onto the layer"), false);
            }
            Err(e) => self.set_status(format!("Paste failed: {e}"), true),
        }
    }

    fn handle_clipboard_keys(&mut self, ctx: &egui::Context) {
        let mut copy = false;
        let mut paste = false;
        for event in ctx.input(|i| i.events.clone()) {
            match event {
                egui::Event::Copy => copy = true,
                egui::Event::Key { key: egui::Key::V, pressed, .. } => {
                    paste |= !pressed && !self.v_down;
                    self.v_down = pressed;
                }
                _ => {}
            }
        }
        let busy = self.screen != Screen::Editor
            || !matches!(self.dialog, Dialog::None)
            || self.transform.is_some()
            || ctx.wants_keyboard_input();
        if busy {
            return;
        }
        if copy {
            self.copy_layer();
        }
        if paste {
            self.paste_clipboard();
        }
    }

    /// Each image dropped on the window becomes a new layer.
    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let files = ctx.input(|i| i.raw.dropped_files.clone());
        if files.is_empty() {
            return;
        }
        if self.screen != Screen::Editor
            || !matches!(self.dialog, Dialog::None)
            || self.transform.is_some()
        {
            self.set_status("Open a project before dropping images", true);
            return;
        }
        for path in files.into_iter().filter_map(|f| f.path) {
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            match self.engine.import_image_as_layer(&path) {
                Ok(_) => self.set_status(format!("Imported {name}"), false),
                Err(e) => self.set_status(format!("Could not import {name}: {e}"), true),
            }
            self.force_full_upload = true;
        }
    }

    fn refresh_projects(&mut self) {
        match self.engine.projects.read_projects_list() {
            Ok(list) => self.projects_cache = list,
            Err(e) => self.set_status(format!("Failed to load projects: {e}"), true),
        }
    }

    fn create_project_from_picker(&mut self, ctx: &egui::Context) {
        let bg = if self.new_bg_transparent {
            [0, 0, 0, 0]
        } else {
            [self.new_bg_rgb[0], self.new_bg_rgb[1], self.new_bg_rgb[2], 255]
        };
        let spec = CanvasSpec {
            name: self.new_name.clone(),
            width: self.new_width,
            height: self.new_height,
            background: bg,
        };

        // UML: GUI -> Eng : runProject() -> Config::readConfig() -> projectRunning
        match self.engine.run_project(spec) {
            Ok(_engine_cfg) => {
                // UML: GUI -> Config : readLayoutConfig() -> show saved layout
                match self.engine.config_store.read_layout_config() {
                    Ok(layout) => {
                        self.layout = layout;
                        apply_photoshop_theme(ctx, self.layout.dark_mode);
                    }
                    Err(e) => {
                        self.set_status(format!("Layout config warning: {e}"), true);
                    }
                }
                self.canvas_error = None;
                self.canvas_texture = None;
                self.force_full_upload = true;
                self.apply_layout_widths_frames = 2;
                self.pan = Vec2::ZERO;
                self.zoom = self.fit_zoom_for_default();
                self.last_saved_label = None;
                self.adjustments = Adjustments::default();
                self.blur_radius = 0;
                self.transform = None;
                self.screen = Screen::Editor;
                self.set_status("Project created — ready to edit", false);
            }
            Err(e) => {
                self.canvas_error = Some(e.to_string());
            }
        }
    }

    fn open_existing_project(&mut self, id: &str, ctx: &egui::Context) {
        match self.engine.open_project(id) {
            Ok(_cfg) => {
                if let Ok(layout) = self.engine.config_store.read_layout_config() {
                    self.layout = layout;
                    apply_photoshop_theme(ctx, self.layout.dark_mode);
                }
                self.canvas_texture = None;
                self.force_full_upload = true;
                self.apply_layout_widths_frames = 2;
                self.pan = Vec2::ZERO;
                self.zoom = self.fit_zoom_for_default();
                self.last_saved_label =
                    Some(format!("Opened at {}", Local::now().format("%H:%M:%S")));
                self.adjustments = Adjustments::default();
                self.blur_radius = 0;
                self.transform = None;
                self.screen = Screen::Editor;
                if let Some(meta) = self.engine.check_project() {
                    let name = meta.name.clone();
                    self.set_status(format!("Opened \"{name}\""), false);
                }
            }
            Err(e) => {
                self.set_status(format!("Failed to open project: {e}"), true);
            }
        }
    }

    fn fit_zoom_for_default(&self) -> f32 {
        if let Some(meta) = self.engine.check_project() {
            let max_w = 1040.0 / meta.width.max(1) as f32;
            let max_h = 700.0 / meta.height.max(1) as f32;
            max_w.min(max_h).clamp(0.15, 2.0)
        } else {
            1.0
        }
    }

    fn perform_save(&mut self) {
        if self.transform.is_some() {
            self.commit_transform();
        }
        if self.engine.active.as_ref().is_some_and(|a| a.has_live_preview()) {
            self.engine.commit_live_preview();
            self.adjustments = Adjustments::default();
            self.blur_radius = 0;
        }
        match self.engine.save_project() {
            Ok(outcome) => {
                let msg = outcome.status_message();
                self.last_saved_label = Some(msg.clone());
                self.set_status(msg, false);
                self.refresh_projects();
            }
            Err(e) => {
                self.set_status(format!("Save failed: {e}"), true);
            }
        }
    }

    fn perform_retire_project(&mut self, save: bool, then: AfterClose, ctx: &egui::Context) {
        self.transform = None;
        self.engine.cancel_live_preview();
        self.adjustments = Adjustments::default();
        self.blur_radius = 0;

        match self.engine.retire_project(save) {
            Ok(saved) => {
                self.canvas_texture = None;
                self.force_full_upload = true;
                self.editing_layer_name = None;
                self.refresh_projects();
                if let Some(outcome) = saved {
                    self.last_saved_label = Some(outcome.status_message());
                } else {
                    self.last_saved_label = None;
                }
                if then == AfterClose::Exit {
                    self.perform_stop_engine_and_exit(ctx);
                } else {
                    self.screen = if then == AfterClose::NewProject {
                        Screen::CanvasPicker
                    } else {
                        Screen::Projects
                    };
                    self.set_status(
                        if save {
                            "Project saved and closed"
                        } else {
                            "Project closed without saving"
                        },
                        false,
                    );
                }
            }
            Err(e) => {
                self.set_status(format!("Failed to close project: {e}"), true);
            }
        }
    }

    fn perform_stop_engine_and_exit(&mut self, ctx: &egui::Context) {
        self.transform = None;
        self.engine.cancel_live_preview();
        let _ = self.engine.config_store.save_layout_config(&self.layout);
        self.engine.stop_engine();
        self.allow_close = true;
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }

    fn save_layout(&mut self) {
        match self.engine.config_store.save_layout_config(&self.layout) {
            Ok(()) => self.set_status(
                format!("Layout saved (Right panel {:.0}px)", self.layout.layers_panel_width),
                false,
            ),
            Err(e) => self.set_status(format!("Failed to save layout: {e}"), true),
        }
    }

    fn open_native_file_dialog(&mut self, kind: FileDialogKind) {
        if self.file_dialog_rx.is_some() {
            return;
        }
        let default_ext = self.engine.config.default_export_format.clone();
        let project_name = self
            .engine
            .check_project()
            .map(|m| m.name.replace(' ', "_"))
            .unwrap_or_else(|| "export".into());

        let (tx, rx) = mpsc::channel();
        self.file_dialog_rx = Some(rx);

        thread::spawn(move || {
            let path = match kind {
                FileDialogKind::Import => run_open_dialog(),
                FileDialogKind::Export => {
                    let start = dirs::picture_dir()
                        .or_else(dirs::home_dir)
                        .unwrap_or_else(|| PathBuf::from("."))
                        .join(format!("{project_name}.{default_ext}"));
                    run_save_dialog(&start)
                }
            };
            let _ = tx.send(FileDialogResult { kind, path });
        });
    }

    fn poll_file_dialog(&mut self, ctx: &egui::Context) {
        let result = if let Some(rx) = &self.file_dialog_rx {
            match rx.try_recv() {
                Ok(res) => Some(res),
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(80));
                    return;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.file_dialog_rx = None;
                    return;
                }
            }
        } else {
            return;
        };

        self.file_dialog_rx = None;
        if let Some(res) = result
            && let Some(path) = res.path
        {
            match res.kind {
                FileDialogKind::Import => match self.engine.import_image_as_layer(&path) {
                    Ok(_) => {
                        self.force_full_upload = true;
                        self.set_status(
                            format!(
                                "Imported {}",
                                path.file_name().unwrap_or_default().to_string_lossy()
                            ),
                            false,
                        );
                    }
                    Err(e) => self.set_status(format!("Import failed: {e}"), true),
                },
                FileDialogKind::Export => {
                    let path = if path.extension().is_none() {
                        path.with_extension(&self.engine.config.default_export_format)
                    } else {
                        path
                    };
                    match self.engine.export_flattened(&path) {
                        Ok(()) => {
                            self.set_status(format!("Exported to {}", path.display()), false)
                        }
                        Err(e) => self.set_status(format!("Export failed: {e}"), true),
                    }
                }
            }
        }
    }

    fn ensure_canvas_texture(&mut self, ctx: &egui::Context) {
        let Some(active) = self.engine.active.as_mut() else {
            return;
        };

        let w = active.meta.width as usize;
        let h = active.meta.height as usize;

        if self.force_full_upload || self.canvas_texture.is_none() || active.dirty_rect.is_some() {
            self.thumbs_stale = true;
        }

        if self.force_full_upload || self.canvas_texture.is_none() {
            let pixels = active.composite();
            let image = ColorImage::from_rgba_unmultiplied([w, h], pixels);
            match &mut self.canvas_texture {
                Some(tex) => tex.set(image, TextureOptions::NEAREST),
                None => {
                    self.canvas_texture = Some(ctx.load_texture(
                        "photorust_canvas",
                        image,
                        TextureOptions::NEAREST,
                    ));
                }
            }
            self.force_full_upload = false;
            return;
        }

        if let Some(maybe_rect) = active.sync_composite()
            && let Some(tex) = &mut self.canvas_texture
        {
            match maybe_rect {
                Some(rect) => {
                    let partial = extract_partial_image(&active.composite_cache, w, rect);
                    tex.set_partial(
                        [rect.x0 as usize, rect.y0 as usize],
                        partial,
                        TextureOptions::NEAREST,
                    );
                }
                None => {
                    let image =
                        ColorImage::from_rgba_unmultiplied([w, h], &active.composite_cache);
                    tex.set(image, TextureOptions::NEAREST);
                }
            }
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if !matches!(self.dialog, Dialog::None) {
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.dialog = Dialog::None;
            }
            return;
        }

        // If Free Transform is active, Enter commits & Escape cancels.
        if self.transform.is_some() {
            if ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
                self.commit_transform();
                return;
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.cancel_transform();
                return;
            }
        }

        if self.transform.is_some() {
            if ctx.input(|i| (i.modifiers.ctrl || i.modifiers.command) && i.key_pressed(egui::Key::S)) {
                self.perform_save();
            }
            return;
        }

        let typing = ctx.wants_keyboard_input();

        let (ctrl, alt, shift) = ctx.input(|i| {
            (
                i.modifiers.ctrl || i.modifiers.command,
                i.modifiers.alt,
                i.modifiers.shift,
            )
        });

        let pressed = |key: egui::Key| ctx.input(|i| i.key_pressed(key));

        // Global app shortcuts
        if ctrl && pressed(egui::Key::Q) {
            self.dialog = Dialog::ConfirmCloseApp;
            return;
        }
        if ctrl && pressed(egui::Key::N) && self.screen != Screen::CanvasPicker {
            self.new_project();
            return;
        }

        if self.screen != Screen::Editor || typing {
            return;
        }

        // Canvas-only Zoom (Ctrl+Plus / Ctrl+= / Ctrl+Minus / Ctrl+0) — GUI stays fixed!
        if ctrl && (pressed(egui::Key::Plus) || pressed(egui::Key::Equals)) {
            self.zoom = (self.zoom * 1.25).min(16.0);
            self.set_status(format!("Zoom: {:.0}%", self.zoom * 100.0), false);
            return;
        }
        if ctrl && pressed(egui::Key::Minus) {
            self.zoom = (self.zoom / 1.25).max(0.05);
            self.set_status(format!("Zoom: {:.0}%", self.zoom * 100.0), false);
            return;
        }
        if ctrl && pressed(egui::Key::Num0) {
            self.zoom = self.fit_zoom_for_default();
            self.pan = Vec2::ZERO;
            self.set_status("Zoom: Fit to screen", false);
            return;
        }
        if ctrl && pressed(egui::Key::Num1) {
            self.zoom = 1.0;
            self.pan = Vec2::ZERO;
            self.set_status("Zoom: 100%", false);
            return;
        }

        // Save, Close, Undo, Redo
        if ctrl && pressed(egui::Key::S) {
            self.perform_save();
            return;
        }
        if ctrl && pressed(egui::Key::W) {
            self.dialog = Dialog::ConfirmCloseProject {
                then: AfterClose::Projects,
            };
            return;
        }
        if ctrl && shift && pressed(egui::Key::Z) {
            if self.engine.redo() {
                self.force_full_upload = true;
                self.set_status("Redo", false);
            }
            return;
        }
        if ctrl && pressed(egui::Key::Z) {
            if self.engine.undo() {
                self.force_full_upload = true;
                self.set_status("Undo", false);
            }
            return;
        }
        if ctrl && pressed(egui::Key::Y) {
            if self.engine.redo() {
                self.force_full_upload = true;
                self.set_status("Redo", false);
            }
            return;
        }

        // Photoshop layer shortcuts
        if ctrl && pressed(egui::Key::J) {
            if let Err(e) = self.engine.duplicate_active_layer() {
                self.set_status(e.to_string(), true);
            } else {
                self.force_full_upload = true;
                self.set_status("Duplicated layer (Ctrl+J)", false);
            }
            return;
        }
        if ctrl && pressed(egui::Key::T) {
            self.begin_transform();
            return;
        }
        if ctrl && pressed(egui::Key::R) {
            self.layout.show_rulers = !self.layout.show_rulers;
            self.set_status(
                if self.layout.show_rulers {
                    "Rulers shown (Ctrl+R)"
                } else {
                    "Rulers hidden (Ctrl+R)"
                },
                false,
            );
            return;
        }
        if ctrl && pressed(egui::Key::Quote) {
            self.layout.show_grid = !self.layout.show_grid;
            self.set_status(
                if self.layout.show_grid {
                    "Grid shown"
                } else {
                    "Grid hidden"
                },
                false,
            );
            return;
        }

        // Alt+Backspace = fill with Foreground color; Ctrl+Backspace = fill with Background color
        if alt && pressed(egui::Key::Backspace) {
            if self.engine.fill_active_layer(self.fg_color).is_ok() {
                self.force_full_upload = true;
                self.set_status("Filled layer with foreground color (Alt+Backspace)", false);
            }
            return;
        }
        if ctrl && pressed(egui::Key::Backspace) {
            if self.engine.fill_active_layer(self.bg_color).is_ok() {
                self.force_full_upload = true;
                self.set_status("Filled layer with background color (Ctrl+Backspace)", false);
            }
            return;
        }

        // Delete key deletes active layer
        if pressed(egui::Key::Delete) {
            match self.engine.delete_active_layer() {
                Ok(()) => {
                    self.force_full_upload = true;
                    self.set_status("Deleted active layer (Delete)", false);
                }
                Err(e) => self.set_status(e.to_string(), true),
            }
            return;
        }

        // Single-key Photoshop tool & color shortcuts
        if !ctrl && !alt {
            if pressed(egui::Key::X) {
                self.swap_fg_bg();
            } else if pressed(egui::Key::D) {
                self.reset_fg_bg();
            } else if pressed(egui::Key::V) {
                self.select_tool(ToolKind::Move);
            } else if pressed(egui::Key::B) {
                self.select_tool(ToolKind::Brush);
            } else if pressed(egui::Key::E) {
                self.select_tool(ToolKind::Eraser);
            } else if pressed(egui::Key::G) {
                self.select_tool(ToolKind::Fill);
            } else if pressed(egui::Key::I) {
                self.select_tool(ToolKind::Eyedropper);
            } else if pressed(egui::Key::U) {
                self.select_tool(self.last_shape_tool);
            } else if pressed(egui::Key::R) {
                self.select_tool(ToolKind::Rect);
            } else if pressed(egui::Key::O) {
                self.select_tool(ToolKind::Ellipse);
            } else if pressed(egui::Key::H) {
                self.select_tool(ToolKind::Hand);
            } else if pressed(egui::Key::Z) {
                self.select_tool(ToolKind::Zoom);
            } else if pressed(egui::Key::OpenBracket) {
                // Exponential decrease
                self.brush_size = (self.brush_size / 1.25).max(1.0);
                self.set_status(format!("Brush size: {:.0}px", self.brush_size), false);
            } else if pressed(egui::Key::CloseBracket) {
                // Exponential increase
                self.brush_size = (self.brush_size * 1.25).min(500.0);
                self.set_status(format!("Brush size: {:.0}px", self.brush_size), false);
            }
        }
    }

    fn render_projects_screen(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("projects_header").show(ctx, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.heading(RichText::new("Photorust").strong().size(22.0));
                ui.label(
                    RichText::new("Layered Photo & Canvas Studio")
                        .weak()
                        .size(13.0),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .button(RichText::new("+ New Project").strong())
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked()
                    {
                        self.canvas_error = None;
                        self.new_name = format!("Project {}", self.projects_cache.len() + 1);
                        self.screen = Screen::CanvasPicker;
                    }
                    let theme_label = if self.layout.dark_mode {
                        "Light"
                    } else {
                        "Dark"
                    };
                    if ui.button(theme_label).clicked() {
                        self.layout.dark_mode = !self.layout.dark_mode;
                        apply_photoshop_theme(ctx, self.layout.dark_mode);
                        let _ = self.engine.config_store.save_layout_config(&self.layout);
                    }
                    if ui.button("Refresh").clicked() {
                        self.refresh_projects();
                    }
                    if ui.button("Quit").clicked() {
                        self.dialog = Dialog::ConfirmCloseApp;
                    }
                });
            });
            ui.add_space(6.0);
        });

        if self.layout.show_status_bar {
            self.render_status_bar(ctx);
        }

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.label("Search:");
                ui.add(
                    egui::TextEdit::singleline(&mut self.search_query)
                        .hint_text("Filter projects by name...")
                        .desired_width(280.0),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("{} project(s)", self.projects_cache.len())).weak(),
                    );
                });
            });
            ui.add_space(12.0);
            ui.separator();
            ui.add_space(12.0);

            let query = self.search_query.trim().to_lowercase();
            let filtered: Vec<ProjectMeta> = self
                .projects_cache
                .iter()
                .filter(|p| query.is_empty() || p.name.to_lowercase().contains(&query))
                .cloned()
                .collect();

            if filtered.is_empty() {
                ui.vertical_centered(|ui| {
                    ui.add_space(80.0);
                    ui.heading("No projects yet");
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("Create a new canvas to start painting or editing images.")
                            .weak(),
                    );
                    ui.add_space(16.0);
                    if ui
                        .button(RichText::new("  + Create Your First Project  ").size(16.0))
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked()
                    {
                        self.canvas_error = None;
                        self.new_name = "Untitled Project".to_string();
                        self.screen = Screen::CanvasPicker;
                    }
                });
                return;
            }

            let mut open_id: Option<String> = None;
            let mut rename_req: Option<(String, String)> = None;
            let mut delete_req: Option<(String, String)> = None;

            egui::ScrollArea::vertical().show(ui, |ui| {
                for proj in &filtered {
                    egui::Frame::group(ui.style())
                        .inner_margin(egui::Margin::same(12))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (swatch_rect, _) = ui.allocate_exact_size(
                                    Vec2::new(56.0, 40.0),
                                    Sense::hover(),
                                );
                                if proj.background[3] == 0 {
                                    draw_checkerboard(ui.painter(), swatch_rect, 8.0);
                                } else {
                                    ui.painter().rect_filled(
                                        swatch_rect,
                                        4.0,
                                        Color32::from_rgb(
                                            proj.background[0],
                                            proj.background[1],
                                            proj.background[2],
                                        ),
                                    );
                                }
                                ui.painter().rect_stroke(
                                    swatch_rect,
                                    4.0,
                                    Stroke::new(1.0_f32, Color32::from_gray(120)),
                                    egui::StrokeKind::Inside,
                                );

                                ui.add_space(8.0);
                                ui.vertical(|ui| {
                                    ui.label(RichText::new(&proj.name).strong().size(16.0));
                                    let updated_local = proj
                                        .updated_at
                                        .with_timezone(&Local)
                                        .format("%Y-%m-%d %H:%M:%S");
                                    ui.label(
                                        RichText::new(format!(
                                            "{} × {} px  •  {} layer(s)  •  Updated {}",
                                            proj.width, proj.height, proj.layer_count, updated_local
                                        ))
                                        .weak()
                                        .size(12.0),
                                    );
                                });

                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui.button("Delete").clicked() {
                                            delete_req = Some((proj.id.clone(), proj.name.clone()));
                                        }
                                        if ui.button("Rename").clicked() {
                                            rename_req = Some((proj.id.clone(), proj.name.clone()));
                                        }
                                        if ui.button(RichText::new("Open").strong()).clicked() {
                                            open_id = Some(proj.id.clone());
                                        }
                                    },
                                );
                            });
                        });
                    ui.add_space(8.0);
                }
            });

            if let Some(id) = open_id {
                self.open_existing_project(&id, ctx);
            }
            if let Some((id, name)) = rename_req {
                self.dialog = Dialog::RenameProject { id, name };
            }
            if let Some((id, name)) = delete_req {
                self.dialog = Dialog::DeleteProject { id, name };
            }
        });
    }

    fn render_canvas_picker(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("canvas_picker_header").show(ctx, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button("← Back to Projects").clicked() {
                    self.screen = Screen::Projects;
                }
                ui.separator();
                ui.heading("Select Canvas");
            });
            ui.add_space(6.0);
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Project Name:").strong());
                    ui.add(
                        egui::TextEdit::singleline(&mut self.new_name)
                            .desired_width(340.0)
                            .hint_text("Enter project name"),
                    );
                });

                ui.add_space(16.0);
                ui.label(
                    RichText::new("Canvas Presets (click anywhere on a card)")
                        .strong()
                        .size(15.0),
                );
                ui.add_space(8.0);

                let presets = default_presets();
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(12.0, 12.0);
                    for preset in presets {
                        let selected =
                            self.new_width == preset.width && self.new_height == preset.height;
                        let card_size = Vec2::new(205.0, 108.0);
                        let (rect, resp) = ui.allocate_exact_size(card_size, Sense::click());
                        let resp = resp.on_hover_cursor(CursorIcon::PointingHand);

                        let fill = if selected {
                            ui.visuals().selection.bg_fill
                        } else if resp.hovered() {
                            ui.visuals().widgets.hovered.bg_fill
                        } else {
                            ui.visuals().faint_bg_color
                        };
                        let border_color = if selected {
                            Color32::from_rgb(56, 189, 248)
                        } else if resp.hovered() {
                            ui.visuals().widgets.hovered.fg_stroke.color
                        } else {
                            ui.visuals().widgets.noninteractive.bg_stroke.color
                        };

                        ui.painter().rect_filled(rect, 8.0, fill);
                        ui.painter().rect_stroke(
                            rect,
                            8.0,
                            Stroke::new(if selected { 2.0_f32 } else { 1.0_f32 }, border_color),
                            egui::StrokeKind::Inside,
                        );

                        let aspect = preset.width as f32 / preset.height as f32;
                        let (pw, ph) = if aspect >= 1.0 {
                            (34.0, (34.0 / aspect).max(14.0))
                        } else {
                            ((30.0 * aspect).max(14.0), 30.0)
                        };
                        let preview_rect = Rect::from_center_size(
                            Pos2::new(rect.right() - 28.0, rect.top() + 30.0),
                            Vec2::new(pw, ph),
                        );
                        ui.painter().rect_stroke(
                            preview_rect,
                            2.0,
                            Stroke::new(
                                1.5_f32,
                                if selected {
                                    Color32::WHITE
                                } else {
                                    Color32::from_gray(150)
                                },
                            ),
                            egui::StrokeKind::Inside,
                        );

                        let text_color = if selected {
                            ui.visuals().strong_text_color()
                        } else {
                            ui.visuals().text_color()
                        };
                        let inner = rect.shrink2(Vec2::new(14.0, 12.0));
                        ui.painter().text(
                            Pos2::new(inner.left(), inner.top() + 2.0),
                            egui::Align2::LEFT_TOP,
                            &preset.name,
                            egui::FontId::proportional(15.0),
                            text_color,
                        );
                        ui.painter().text(
                            Pos2::new(inner.left(), inner.top() + 28.0),
                            egui::Align2::LEFT_TOP,
                            format!("{} × {} px", preset.width, preset.height),
                            egui::FontId::monospace(12.0),
                            text_color,
                        );
                        ui.painter().text(
                            Pos2::new(inner.left(), inner.top() + 52.0),
                            egui::Align2::LEFT_TOP,
                            &preset.description,
                            egui::FontId::proportional(11.5),
                            ui.visuals().weak_text_color(),
                        );
                        if selected {
                            ui.painter().text(
                                Pos2::new(inner.left(), inner.bottom()),
                                egui::Align2::LEFT_BOTTOM,
                                "Selected",
                                egui::FontId::proportional(11.0),
                                Color32::from_rgb(56, 189, 248),
                            );
                        }

                        if resp.clicked() {
                            self.new_width = preset.width;
                            self.new_height = preset.height;
                        }
                    }
                });

                ui.add_space(20.0);
                ui.separator();
                ui.add_space(14.0);
                ui.label(
                    RichText::new("Custom Dimensions & Background")
                        .strong()
                        .size(15.0),
                );
                ui.add_space(10.0);

                egui::Grid::new("custom_canvas_grid")
                    .num_columns(2)
                    .spacing([18.0, 12.0])
                    .show(ui, |ui| {
                        ui.label("Width (px):");
                        ui.add(egui::DragValue::new(&mut self.new_width).range(16..=8192));
                        ui.end_row();

                        ui.label("Height (px):");
                        ui.add(egui::DragValue::new(&mut self.new_height).range(16..=8192));
                        ui.end_row();

                        ui.label("Background:");
                        ui.horizontal(|ui| {
                            if ui
                                .selectable_label(!self.new_bg_transparent, "  Solid Color  ")
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .clicked()
                            {
                                self.new_bg_transparent = false;
                            }
                            if ui
                                .selectable_label(self.new_bg_transparent, "  Transparent  ")
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .clicked()
                            {
                                self.new_bg_transparent = true;
                            }

                            ui.add_space(8.0);
                            if self.new_bg_transparent {
                                let (chk_rect, _) = ui.allocate_exact_size(
                                    Vec2::new(34.0, 22.0),
                                    Sense::hover(),
                                );
                                draw_checkerboard(ui.painter(), chk_rect, 6.0);
                                ui.painter().rect_stroke(
                                    chk_rect,
                                    3.0,
                                    Stroke::new(1.0_f32, Color32::from_gray(120)),
                                    egui::StrokeKind::Inside,
                                );
                                ui.label(RichText::new("No background (alpha)").weak().size(12.0));
                            } else {
                                ui.color_edit_button_srgb(&mut self.new_bg_rgb);
                                ui.label(
                                    RichText::new(format!(
                                        "#{:02X}{:02X}{:02X}",
                                        self.new_bg_rgb[0], self.new_bg_rgb[1], self.new_bg_rgb[2]
                                    ))
                                    .weak()
                                    .size(12.0),
                                );
                            }
                        });
                        ui.end_row();
                    });

                if let Some(err) = &self.canvas_error {
                    ui.add_space(10.0);
                    ui.colored_label(Color32::from_rgb(239, 68, 68), err);
                }

                ui.add_space(24.0);
                ui.horizontal(|ui| {
                    if ui
                        .button(RichText::new("  Create & Open Canvas  ").strong().size(15.0))
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked()
                    {
                        self.create_project_from_picker(ctx);
                    }
                    if ui
                        .button("Cancel")
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked()
                    {
                        self.screen = Screen::Projects;
                    }
                });
            });
        });
    }

    fn render_editor_screen(&mut self, ctx: &egui::Context) {
        self.ensure_canvas_texture(ctx);

        // 1. Photoshop-style Top Menu Bar (File / Edit / Image / Layer / View)
        egui::TopBottomPanel::top("ps_menu_bar")
            .frame(egui::Frame::side_top_panel(&ctx.style()).inner_margin(egui::Margin::symmetric(8, 3)))
            .show(ctx, |ui| {
                egui::menu::bar(ui, |ui| {
                    if self.transform.is_some() {
                        ui.disable();
                    }
                    ui.menu_button("File", |ui| {
                        if ui.button("New Project\tCtrl+N").clicked() {
                            ui.close_menu();
                            self.new_project();
                        }
                        if ui.button("Projects / Home").clicked() {
                            ui.close_menu();
                            self.dialog = Dialog::ConfirmCloseProject {
                                then: AfterClose::Projects,
                            };
                        }
                        ui.separator();
                        if ui.button("Save\tCtrl+S").clicked() {
                            ui.close_menu();
                            self.perform_save();
                        }
                        if ui.button("Import Image...").clicked() {
                            ui.close_menu();
                            self.open_native_file_dialog(FileDialogKind::Import);
                        }
                        if ui.button("Export Image...").clicked() {
                            ui.close_menu();
                            self.open_native_file_dialog(FileDialogKind::Export);
                        }
                        ui.separator();
                        if ui.button("Close Project\tCtrl+W").clicked() {
                            ui.close_menu();
                            self.dialog = Dialog::ConfirmCloseProject {
                                then: AfterClose::Projects,
                            };
                        }
                        if ui.button("Quit\tCtrl+Q").clicked() {
                            ui.close_menu();
                            self.dialog = Dialog::ConfirmCloseApp;
                        }
                    });

                    let (can_undo, can_redo) = match &self.engine.active {
                        Some(a) => (a.can_undo(), a.can_redo()),
                        None => (false, false),
                    };

                    ui.menu_button("Edit", |ui| {
                        if ui
                            .add_enabled(can_undo, egui::Button::new("Undo\tCtrl+Z"))
                            .clicked()
                        {
                            ui.close_menu();
                            if self.engine.undo() {
                                self.force_full_upload = true;
                            }
                        }
                        if ui
                            .add_enabled(can_redo, egui::Button::new("Redo\tCtrl+Shift+Z"))
                            .clicked()
                        {
                            ui.close_menu();
                            if self.engine.redo() {
                                self.force_full_upload = true;
                            }
                        }
                        ui.separator();
                        if ui.button("Fill with Foreground\tAlt+Backspace").clicked() {
                            ui.close_menu();
                            if self.engine.fill_active_layer(self.fg_color).is_ok() {
                                self.force_full_upload = true;
                            }
                        }
                        if ui.button("Fill with Background\tCtrl+Backspace").clicked() {
                            ui.close_menu();
                            if self.engine.fill_active_layer(self.bg_color).is_ok() {
                                self.force_full_upload = true;
                            }
                        }
                        ui.separator();
                        if ui.button("Free Transform\tCtrl+T").clicked() {
                            ui.close_menu();
                            self.begin_transform();
                        }
                        if ui.button("Swap FG/BG\tX").clicked() {
                            ui.close_menu();
                            self.swap_fg_bg();
                        }
                        if ui.button("Reset FG/BG\tD").clicked() {
                            ui.close_menu();
                            self.reset_fg_bg();
                        }
                        ui.separator();
                        if ui.button("Save Layout").clicked() {
                            ui.close_menu();
                            self.save_layout();
                        }
                    });

                    ui.menu_button("Image", |ui| {
                        if ui.button("Flip Layer Horizontal").clicked() {
                            ui.close_menu();
                            if self.engine.flip_active_layer_horizontal().is_ok() {
                                self.force_full_upload = true;
                            }
                        }
                        if ui.button("Flip Layer Vertical").clicked() {
                            ui.close_menu();
                            if self.engine.flip_active_layer_vertical().is_ok() {
                                self.force_full_upload = true;
                            }
                        }
                    });

                    ui.menu_button("Layer", |ui| {
                        if ui.button("New Layer").clicked() {
                            ui.close_menu();
                            if self.engine.add_layer(None).is_ok() {
                                self.force_full_upload = true;
                            }
                        }
                        if ui.button("Duplicate Layer\tCtrl+J").clicked() {
                            ui.close_menu();
                            if self.engine.duplicate_active_layer().is_ok() {
                                self.force_full_upload = true;
                            }
                        }
                        if ui.button("Delete Layer\tDelete").clicked() {
                            ui.close_menu();
                            match self.engine.delete_active_layer() {
                                Ok(()) => self.force_full_upload = true,
                                Err(e) => self.set_status(e.to_string(), true),
                            }
                        }
                        if ui.button("Clear Layer").clicked() {
                            ui.close_menu();
                            if self.engine.clear_active_layer().is_ok() {
                                self.force_full_upload = true;
                            }
                        }
                    });

                    ui.menu_button("View", |ui| {
                        if ui.button("Zoom In\tCtrl++").clicked() {
                            self.zoom = (self.zoom * 1.25).min(16.0);
                        }
                        if ui.button("Zoom Out\tCtrl+-").clicked() {
                            self.zoom = (self.zoom / 1.25).max(0.05);
                        }
                        if ui.button("Fit on Screen\tCtrl+0").clicked() {
                            self.zoom = self.fit_zoom_for_default();
                            self.pan = Vec2::ZERO;
                        }
                        if ui.button("100%\tCtrl+1").clicked() {
                            self.zoom = 1.0;
                            self.pan = Vec2::ZERO;
                        }
                        ui.separator();
                        ui.checkbox(&mut self.layout.show_rulers, "Rulers\tCtrl+R");
                        ui.checkbox(&mut self.layout.show_grid, "Grid\tCtrl+'");
                        if ui.checkbox(&mut self.layout.snap, "Snap to Canvas").changed() {
                            let on = if self.layout.snap { "on" } else { "off" };
                            match self.engine.config_store.save_layout_config(&self.layout) {
                                Ok(()) => self.set_status(format!("Snap to canvas {on}"), false),
                                Err(e) => self.set_status(format!("Failed to save setting: {e}"), true),
                            }
                        }
                        ui.separator();
                        ui.checkbox(&mut self.layout.show_tools_panel, "Tools Rail");
                        ui.checkbox(&mut self.layout.show_layers_panel, "Right Dock");
                        ui.separator();
                        if ui
                            .button(if self.layout.dark_mode {
                                "Switch to Light Theme"
                            } else {
                                "Switch to Dark Theme"
                            })
                            .clicked()
                        {
                            ui.close_menu();
                            self.layout.dark_mode = !self.layout.dark_mode;
                            apply_photoshop_theme(ctx, self.layout.dark_mode);
                        }
                    });
                });
            });

        // 2. Photoshop-style Horizontal Tool Options Bar
        egui::TopBottomPanel::top("ps_options_bar")
            .frame(
                egui::Frame::side_top_panel(&ctx.style())
                    .fill(if self.layout.dark_mode {
                        Color32::from_rgb(56, 56, 56)
                    } else {
                        Color32::from_rgb(236, 236, 236)
                    })
                    .inner_margin(egui::Margin::symmetric(10, 4)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if icon_button(ui, Icon::Home, "Home (projects)").clicked() {
                        self.dialog = Dialog::ConfirmCloseProject { then: AfterClose::Projects };
                    }
                    ui.separator();
                    ui.label(RichText::new(self.tool.label()).strong().size(12.5));
                    ui.separator();

                    match self.tool {
                        ToolKind::Brush | ToolKind::Eraser => {
                            // Exponential (logarithmic) brush size slider!
                            ui.label("Size:");
                            ui.add(
                                egui::Slider::new(&mut self.brush_size, 1.0..=500.0)
                                    .logarithmic(true)
                                    .suffix(" px")
                                    .max_decimals(0),
                            );
                            ui.separator();
                            ui.label("Opacity:");
                            ui.add(egui::Slider::new(&mut self.brush_opacity, 0.05..=1.0));
                            ui.separator();
                            ui.label("Hardness:");
                            ui.add(egui::Slider::new(&mut self.brush_hardness, 0.05..=1.0));
                        }
                        ToolKind::Fill => {
                            ui.label("Tolerance:");
                            ui.add(egui::Slider::new(&mut self.fill_tolerance, 0..=120));
                            ui.separator();
                            ui.label(
                                RichText::new("Alt+Backspace: Fill FG  •  Ctrl+Backspace: Fill BG")
                                    .weak()
                                    .size(11.5),
                            );
                        }
                        ToolKind::Rect | ToolKind::Ellipse => {
                            ui.checkbox(&mut self.shape_filled, "Filled");
                            ui.separator();
                            ui.label("Stroke:");
                            ui.add(
                                egui::Slider::new(&mut self.brush_size, 1.0..=80.0)
                                    .clamping(egui::SliderClamping::Never)
                                    .logarithmic(true)
                                    .suffix(" px")
                                    .max_decimals(0),
                            );
                        }
                        ToolKind::Move => {
                            ui.checkbox(&mut self.auto_select, "Auto-select layer");
                            ui.separator();
                            ui.checkbox(&mut self.show_transform_controls, "Show transform controls");
                            ui.separator();
                            for (icon, tip, x, y) in [
                                (Icon::Align(false, 0.0), "Align left edges", Some(0.0), None),
                                (Icon::Align(false, 0.5), "Align horizontal centers", Some(0.5), None),
                                (Icon::Align(false, 1.0), "Align right edges", Some(1.0), None),
                                (Icon::Align(true, 0.0), "Align top edges", None, Some(0.0)),
                                (Icon::Align(true, 0.5), "Align vertical centers", None, Some(0.5)),
                                (Icon::Align(true, 1.0), "Align bottom edges", None, Some(1.0)),
                            ] {
                                if icon_button(ui, icon, tip).clicked() {
                                    match self.engine.align_active_layer(x, y) {
                                        Ok(()) => self.force_full_upload = true,
                                        Err(e) => self.set_status(e.to_string(), true),
                                    }
                                }
                            }
                        }
                        ToolKind::Eyedropper => {
                            ui.label(
                                RichText::new("Click canvas to sample Foreground color")
                                    .weak()
                                    .size(11.5),
                            );
                        }
                        ToolKind::Hand => {
                            ui.label(RichText::new("Drag canvas to pan").weak().size(11.5));
                        }
                        ToolKind::Zoom => {
                            ui.label(
                                RichText::new("Click to zoom in  •  Alt+Click to zoom out")
                                    .weak()
                                    .size(11.5),
                            );
                        }
                    }

                    // Active Free Transform action buttons
                    if self.transform.is_some() {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button(RichText::new("Apply (Enter)").strong()).clicked() {
                                self.commit_transform();
                            }
                            if ui.button("Cancel (Esc)").clicked() {
                                self.cancel_transform();
                            }
                        });
                    }
                });
            });

        // 3. Bottom Status Bar (Photoshop style: zoom %, RGB/8, saved timestamp)
        if self.layout.show_status_bar {
            self.render_status_bar(ctx);
        }

        // 4. Left Narrow Vertical Tool Rail (Photoshop style, ~48px wide)
        if self.layout.show_tools_panel {
            egui::SidePanel::left("ps_tool_rail")
                .resizable(false)
                .exact_width(86.0)
                .frame(
                    egui::Frame::side_top_panel(&ctx.style())
                        .fill(if self.layout.dark_mode {
                            Color32::from_rgb(56, 56, 56)
                        } else {
                            Color32::from_rgb(232, 232, 232)
                        })
                        .inner_margin(egui::Margin::symmetric(6, 8)),
                )
                .show(ctx, |ui| {
                    if self.transform.is_some() {
                        ui.disable();
                    }
                    self.render_vertical_tool_rail(ui);
                });
        }

        // 5. Right Docked 3-Section Panel Stack (Color/Swatches, Adjustments, Layers)
        let force_widths = self.apply_layout_widths_frames > 0;
        if self.layout.show_layers_panel {
            let mut panel = egui::SidePanel::right("ps_right_dock")
                .width_range(240.0..=520.0)
                .frame(
                    egui::Frame::side_top_panel(&ctx.style())
                        .fill(if self.layout.dark_mode {
                            Color32::from_rgb(58, 58, 58)
                        } else {
                            Color32::from_rgb(236, 236, 236)
                        })
                        .inner_margin(egui::Margin::same(6)),
                );
            panel = if force_widths {
                panel.exact_width(self.layout.layers_panel_width.clamp(240.0, 520.0))
            } else {
                panel.default_width(self.layout.layers_panel_width.clamp(240.0, 520.0))
            };
            let resp = panel.show(ctx, |ui| {
                if self.transform.is_some() {
                    ui.disable();
                }
                self.render_right_dock(ui);
            });
            if !force_widths {
                self.layout.layers_panel_width = resp.response.rect.width().clamp(240.0, 520.0);
            }
        }

        if self.apply_layout_widths_frames > 0 {
            self.apply_layout_widths_frames -= 1;
        }

        // 6. Center Document Tab Bar + Dark Canvas Viewport + Optional Rulers
        egui::TopBottomPanel::top("ps_doc_tab")
            .frame(
                egui::Frame::side_top_panel(&ctx.style())
                    .fill(if self.layout.dark_mode {
                        Color32::from_rgb(44, 44, 44)
                    } else {
                        Color32::from_rgb(218, 218, 218)
                    })
                    .inner_margin(egui::Margin::symmetric(8, 3)),
            )
            .show(ctx, |ui| {
                if let Some(a) = &self.engine.active {
                    ui.horizontal(|ui| {
                        if ui.small_button("×").on_hover_text("Close project (Ctrl+W)").clicked() {
                            self.dialog = Dialog::ConfirmCloseProject { then: AfterClose::Projects };
                        }
                        let dirty_mark = if a.dirty { " *" } else { "" };
                        let title = format!("{} @ {:.1}% (RGBA/8){}", a.meta.name, self.zoom * 100.0, dirty_mark);
                        ui.label(RichText::new(title).strong().size(12.0));
                    });
                }
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::central_panel(&ctx.style()).fill(if self.layout.dark_mode {
                Color32::from_rgb(40, 40, 40)
            } else {
                Color32::from_rgb(205, 205, 205)
            }))
            .show(ctx, |ui| {
                self.render_canvas_viewport(ui);
            });
    }

    fn render_vertical_tool_rail(&mut self, ui: &mut egui::Ui) {
        let btn_size = Vec2::splat(34.0);

        ui.vertical_centered(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(4.0, 5.0);

            ui.horizontal_wrapped(|ui| {
            // Move (V)
            self.tool_icon_btn(ui, btn_size, ToolKind::Move, false, "Move (V)");

            // Paint group (Brush / Eraser)
            let paint_active = matches!(self.tool, ToolKind::Brush | ToolKind::Eraser);
            let (p_rect, p_resp) = ui.allocate_exact_size(btn_size, Sense::click());
            let p_resp = p_resp
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text("Paint group: Brush (B) / Eraser (E)");
            draw_tool_button_bg(ui, p_rect, paint_active, p_resp.hovered());
            draw_tool_icon(ui.painter(), p_rect, self.last_paint_tool, paint_active);
            draw_group_chevron(ui.painter(), p_rect);
            if p_resp.clicked() {
                self.select_tool(self.last_paint_tool);
                self.paint_menu_open = !self.paint_menu_open;
                self.shapes_menu_open = false;
            } else if p_resp.hovered() {
                self.paint_menu_open = true;
                self.shapes_menu_open = false;
            }
            if self.paint_menu_open {
                let area_pos = p_rect.right_top() + Vec2::new(6.0, 0.0);
                let mut keep_open = p_resp.hovered();
                let area = egui::Area::new(egui::Id::new("paint_flyout"))
                    .fixed_pos(area_pos)
                    .order(egui::Order::Foreground)
                    .show(ui.ctx(), |ui| {
                        egui::Frame::popup(ui.style()).show(ui, |ui| {
                            if ui
                                .selectable_label(self.tool == ToolKind::Brush, "Brush (B)")
                                .clicked()
                            {
                                self.select_tool(ToolKind::Brush);
                                self.paint_menu_open = false;
                            }
                            if ui
                                .selectable_label(self.tool == ToolKind::Eraser, "Eraser (E)")
                                .clicked()
                            {
                                self.select_tool(ToolKind::Eraser);
                                self.paint_menu_open = false;
                            }
                        });
                    });
                if area.response.hovered() {
                    keep_open = true;
                }
                if !keep_open && !ui.input(|i| i.pointer.any_down()) {
                    // Close when pointer leaves both icon and flyout
                    if let Some(pos) = ui.input(|i| i.pointer.hover_pos()) {
                        let bridge = Rect::from_min_max(p_rect.min, area.response.rect.max);
                        if !bridge.expand(8.0).contains(pos) {
                            self.paint_menu_open = false;
                        }
                    }
                }
            }

            // Fill (G)
            self.tool_icon_btn(ui, btn_size, ToolKind::Fill, false, "Fill Bucket (G)");

            // Eyedropper (I)
            self.tool_icon_btn(ui, btn_size, ToolKind::Eyedropper, false, "Eyedropper (I)");

            // Shapes group (Rect / Ellipse)
            let shape_active = matches!(self.tool, ToolKind::Rect | ToolKind::Ellipse);
            let (s_rect, s_resp) = ui.allocate_exact_size(btn_size, Sense::click());
            let s_resp = s_resp
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text("Shapes group: Rectangle (R) / Ellipse (O)");
            draw_tool_button_bg(ui, s_rect, shape_active, s_resp.hovered());
            draw_tool_icon(ui.painter(), s_rect, self.last_shape_tool, shape_active);
            draw_group_chevron(ui.painter(), s_rect);
            if s_resp.clicked() {
                self.select_tool(self.last_shape_tool);
                self.shapes_menu_open = !self.shapes_menu_open;
                self.paint_menu_open = false;
            } else if s_resp.hovered() {
                self.shapes_menu_open = true;
                self.paint_menu_open = false;
            }
            if self.shapes_menu_open {
                let area_pos = s_rect.right_top() + Vec2::new(6.0, 0.0);
                let mut keep_open = s_resp.hovered();
                let area = egui::Area::new(egui::Id::new("shapes_flyout"))
                    .fixed_pos(area_pos)
                    .order(egui::Order::Foreground)
                    .show(ui.ctx(), |ui| {
                        egui::Frame::popup(ui.style()).show(ui, |ui| {
                            if ui
                                .selectable_label(self.tool == ToolKind::Rect, "Rectangle (R)")
                                .clicked()
                            {
                                self.select_tool(ToolKind::Rect);
                                self.shapes_menu_open = false;
                            }
                            if ui
                                .selectable_label(self.tool == ToolKind::Ellipse, "Ellipse (O)")
                                .clicked()
                            {
                                self.select_tool(ToolKind::Ellipse);
                                self.shapes_menu_open = false;
                            }
                        });
                    });
                if area.response.hovered() {
                    keep_open = true;
                }
                if !keep_open && !ui.input(|i| i.pointer.any_down()) {
                    if let Some(pos) = ui.input(|i| i.pointer.hover_pos()) {
                        let bridge = Rect::from_min_max(s_rect.min, area.response.rect.max);
                        if !bridge.expand(8.0).contains(pos) {
                            self.shapes_menu_open = false;
                        }
                    }
                }
            }

            // Hand (H) & Zoom (Z)
            self.tool_icon_btn(ui, btn_size, ToolKind::Hand, false, "Hand / Pan (H)");
            self.tool_icon_btn(ui, btn_size, ToolKind::Zoom, false, "Zoom (Z)");

            });

            ui.add_space(16.0);
            ui.separator();
            ui.add_space(8.0);

            // Photoshop-style FG / BG overlapping swatches + Swap (X) + Reset (D)
            let (sw_rect, _) = ui.allocate_exact_size(Vec2::new(36.0, 36.0), Sense::hover());
            let bg_box = Rect::from_min_size(sw_rect.min + Vec2::new(12.0, 12.0), Vec2::splat(21.0));
            let fg_box = Rect::from_min_size(sw_rect.min + Vec2::new(2.0, 2.0), Vec2::splat(21.0));

            let bg_resp = ui.interact(bg_box, egui::Id::new("bg_swatch"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text("Background color (click to edit)");
            let fg_resp = ui.interact(fg_box, egui::Id::new("fg_swatch"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text("Foreground color (click to edit)");

            let bg_c = Color32::from_rgba_unmultiplied(
                self.bg_color[0],
                self.bg_color[1],
                self.bg_color[2],
                255,
            );
            let fg_c = Color32::from_rgba_unmultiplied(
                self.fg_color[0],
                self.fg_color[1],
                self.fg_color[2],
                255,
            );

            ui.painter().rect_filled(bg_box, 2.0, bg_c);
            ui.painter().rect_stroke(
                bg_box,
                2.0,
                Stroke::new(1.0_f32, Color32::from_gray(190)),
                egui::StrokeKind::Inside,
            );
            ui.painter().rect_filled(fg_box, 2.0, fg_c);
            ui.painter().rect_stroke(
                fg_box,
                2.0,
                Stroke::new(1.0_f32, Color32::from_gray(230)),
                egui::StrokeKind::Inside,
            );

            if fg_resp.clicked() {
                self.editing_bg_swatch = false;
                self.color_tab = ColorTab::Color;
                self.show_color_dock = true;
            }
            if bg_resp.clicked() {
                self.editing_bg_swatch = true;
                self.color_tab = ColorTab::Color;
                self.show_color_dock = true;
            }

            ui.horizontal(|ui| {
                if ui
                    .small_button("Swap")
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text("Swap Foreground / Background (X)")
                    .clicked()
                {
                    self.swap_fg_bg();
                }
                if ui
                    .small_button("BW")
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text("Reset to Black / White (D)")
                    .clicked()
                {
                    self.reset_fg_bg();
                }
            });
        });
    }

    fn tool_icon_btn(
        &mut self,
        ui: &mut egui::Ui,
        size: Vec2,
        tool: ToolKind,
        has_group: bool,
        tooltip: &str,
    ) {
        let active = self.tool == tool;
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
        let resp = resp
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(tooltip);
        draw_tool_button_bg(ui, rect, active, resp.hovered());
        draw_tool_icon(ui.painter(), rect, tool, active);
        if has_group {
            draw_group_chevron(ui.painter(), rect);
        }
        if resp.clicked() {
            self.select_tool(tool);
            self.paint_menu_open = false;
            self.shapes_menu_open = false;
        }
    }

    fn render_right_dock(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Layers").strong().size(13.0));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.toggle_value(&mut self.show_adjustments_dock, "Adjustments");
                ui.toggle_value(&mut self.show_color_dock, "Color");
            });
        });
        ui.separator();

        // Section 1: Color / Swatches (top dock)
        if self.show_color_dock {
            ui.scope(|ui| {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.color_tab, ColorTab::Color, "Color");
                    ui.selectable_value(&mut self.color_tab, ColorTab::Swatches, "Swatches");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let label = if self.editing_bg_swatch { "BG" } else { "FG" };
                        if ui
                            .small_button(label)
                            .on_hover_text("Toggle editing Foreground / Background")
                            .clicked()
                        {
                            self.editing_bg_swatch = !self.editing_bg_swatch;
                        }
                    });
                });
                ui.separator();

                let active_color = if self.editing_bg_swatch {
                    &mut self.bg_color
                } else {
                    &mut self.fg_color
                };

                match self.color_tab {
                    ColorTab::Color => {
                        ui.horizontal(|ui| {
                            ui.label(if self.editing_bg_swatch {
                                "Background:"
                            } else {
                                "Foreground:"
                            });
                            ui.color_edit_button_srgba_unmultiplied(active_color);
                            ui.label(
                                RichText::new(format!(
                                    "#{:02X}{:02X}{:02X}",
                                    active_color[0], active_color[1], active_color[2]
                                ))
                                .monospace()
                                .size(11.5),
                            );
                        });
                    }
                    ColorTab::Swatches => {
                        let palette: &[[u8; 4]] = &[
                            [0, 0, 0, 255],
                            [64, 64, 64, 255],
                            [128, 128, 128, 255],
                            [192, 192, 192, 255],
                            [255, 255, 255, 255],
                            [239, 68, 68, 255],
                            [249, 115, 22, 255],
                            [234, 179, 8, 255],
                            [34, 197, 94, 255],
                            [20, 184, 166, 255],
                            [59, 130, 246, 255],
                            [99, 102, 241, 255],
                            [168, 85, 247, 255],
                            [236, 72, 153, 255],
                        ];
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::splat(4.0);
                            for &c in palette {
                                let color = Color32::from_rgba_unmultiplied(c[0], c[1], c[2], 255);
                                let (rect, sw_resp) =
                                    ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
                                let sw_resp = sw_resp.on_hover_cursor(CursorIcon::PointingHand);
                                ui.painter().rect_filled(rect, 2.0, color);
                                let stroke_col = if *active_color == c {
                                    Color32::from_rgb(56, 189, 248)
                                } else {
                                    Color32::from_gray(90)
                                };
                                ui.painter().rect_stroke(
                                    rect,
                                    2.0,
                                    Stroke::new(1.5_f32, stroke_col),
                                    egui::StrokeKind::Inside,
                                );
                                if sw_resp.clicked() {
                                    *active_color = c;
                                }
                            }
                        });
                    }
                }
            });
        }

        // Section 2: Adjustments & Live Filters (middle dock)
        if self.show_adjustments_dock {
            ui.separator();
            self.render_adjustments_tab(ui);
            ui.separator();
        }

        self.render_layers_tab(ui);
    }

    fn render_canvas_viewport(&mut self, ui: &mut egui::Ui) {
        let full_rect = ui.available_rect_before_wrap();
        let ruler_thickness = if self.layout.show_rulers { RULER_PX } else { 0.0 };

        let viewport_rect = Rect::from_min_max(
            full_rect.min + Vec2::splat(ruler_thickness),
            full_rect.max,
        );

        let response = ui.allocate_rect(viewport_rect, Sense::click_and_drag());

        // Scroll wheel zooms canvas
        if response.hovered() {
            let scroll = ui.input(|i| i.raw_scroll_delta.y);
            if scroll.abs() > 0.1 {
                let factor = if scroll > 0.0 { 1.1 } else { 1.0 / 1.1 };
                self.zoom = (self.zoom * factor).clamp(0.05, 16.0);
            }
        }

        // Space + drag pans with any tool, without touching the image.
        let space = ui.input(|i| i.key_down(egui::Key::Space)) && !ui.ctx().wants_keyboard_input();
        if response.drag_started_by(egui::PointerButton::Primary) {
            self.space_panning = space;
        }
        let pan_mode = if response.dragged() || response.drag_stopped() {
            self.space_panning
        } else {
            space
        };
        if pan_mode && response.hovered() {
            ui.ctx().set_cursor_icon(if response.dragged() {
                CursorIcon::Grabbing
            } else {
                CursorIcon::Grab
            });
        }

        // Middle-button pan or Hand tool drag
        if response.dragged_by(egui::PointerButton::Middle)
            || (pan_mode && response.dragged_by(egui::PointerButton::Primary))
            || (!pan_mode
                && self.tool == ToolKind::Hand && response.dragged_by(egui::PointerButton::Primary))
        {
            self.pan += response.drag_delta();
        }

        let (cw, ch) = match &self.engine.active {
            Some(a) => (a.meta.width as f32, a.meta.height as f32),
            None => return,
        };

        let display_size = Vec2::new(cw * self.zoom, ch * self.zoom);
        let canvas_rect = Rect::from_center_size(viewport_rect.center() + self.pan, display_size);

        #[cfg(test)]
        {
            self.canvas_rect = canvas_rect;
        }

        // Clip canvas drawing inside viewport (so rulers never get painted over)
        let clipped_painter = ui.painter().with_clip_rect(viewport_rect);

        // Transparency checkerboard
        draw_checkerboard(&clipped_painter, canvas_rect, 12.0);

        if let Some(tex) = &self.canvas_texture {
            clipped_painter.image(
                tex.id(),
                canvas_rect,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        }

        // Adaptive grid overlay
        if self.layout.show_grid {
            let candidate_steps: &[f32] = &[1.0, 4.0, 8.0, 16.0, 32.0, 64.0, 128.0, 256.0];
            let step = candidate_steps
                .iter()
                .copied()
                .find(|&s| s * self.zoom >= 18.0)
                .unwrap_or(256.0);
            let screen_step = step * self.zoom;
            let grid_stroke =
                Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(120, 130, 145, 115));

            let mut x = canvas_rect.left() + screen_step;
            while x < canvas_rect.right() - 0.5 {
                clipped_painter.line_segment(
                    [
                        Pos2::new(x, canvas_rect.top()),
                        Pos2::new(x, canvas_rect.bottom()),
                    ],
                    grid_stroke,
                );
                x += screen_step;
            }
            let mut y = canvas_rect.top() + screen_step;
            while y < canvas_rect.bottom() - 0.5 {
                clipped_painter.line_segment(
                    [
                        Pos2::new(canvas_rect.left(), y),
                        Pos2::new(canvas_rect.right(), y),
                    ],
                    grid_stroke,
                );
                y += screen_step;
            }
        }

        clipped_painter.rect_stroke(
            canvas_rect,
            0.0,
            Stroke::new(1.0_f32, Color32::from_gray(110)),
            egui::StrokeKind::Outside,
        );

        let zoom = self.zoom;
        let to_canvas = |screen_pos: Pos2| -> Pos2 {
            Pos2::new(
                (screen_pos.x - canvas_rect.left()) / zoom,
                (screen_pos.y - canvas_rect.top()) / zoom,
            )
        };
        let to_screen = |canvas_pos: Pos2| -> Pos2 {
            canvas_rect.left_top() + canvas_pos.to_vec2() * zoom
        };

        // Handle Free Transform (Ctrl+T) dashed box & corner handles
        if pan_mode {
            // The drag belongs to the view.
        } else if self.transform.is_some() {
            self.handle_free_transform(&response, &clipped_painter, &to_canvas, &to_screen);
        } else {
            self.handle_canvas_tool_interaction(
                &response,
                &clipped_painter,
                canvas_rect,
                cw,
                ch,
                &to_canvas,
            );
        }

        // Draw dashed layer bounds when Move tool has "Show Transform Controls" checked
        if self.transform.is_none()
            && self.tool == ToolKind::Move
            && self.show_transform_controls
            && let Some(layer) = self.engine.active.as_ref().and_then(|a| a.current_layer())
        {
            let (x0, y0, x1, y1) = layer.content_bounds();
            let br = Rect::from_min_max(to_screen(Pos2::new(x0, y0)), to_screen(Pos2::new(x1, y1)));
            draw_dashed_rect(&clipped_painter, br, Color32::from_rgb(56, 189, 248));
            let corners = [br.left_top(), br.right_top(), br.left_bottom(), br.right_bottom()];
            for c in corners {
                clipped_painter.rect_filled(Rect::from_center_size(c, Vec2::splat(9.0)), 1.0, Color32::WHITE);
            }
            if let Some(p) = response.hover_pos() {
                let on_corner = corners.iter().any(|c| p.distance(*c) <= 10.0);
                if on_corner || on_outline(br, p) {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
                // Dragging a corner handle starts Free Transform.
                if on_corner && response.is_pointer_button_down_on() {
                    self.move_dragging = None;
                    self.begin_transform();
                }
            }
        }

        // Brush cursor preview
        if self.transform.is_none()
            && matches!(self.tool, ToolKind::Brush | ToolKind::Eraser)
            && let Some(hover) = response.hover_pos()
            && canvas_rect.contains(hover)
        {
            let radius = (self.brush_size * 0.5 * self.zoom).max(2.0);
            clipped_painter.circle_stroke(
                hover,
                radius,
                Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 210)),
            );
        }

        // Photoshop Pixel Rulers (Ctrl+R)
        if self.layout.show_rulers {
            draw_rulers(ui.painter(), full_rect, ruler_thickness, canvas_rect, self.zoom);
        }
    }

    fn handle_free_transform(
        &mut self,
        response: &egui::Response,
        painter: &egui::Painter,
        to_canvas: &dyn Fn(Pos2) -> Pos2,
        to_screen: &dyn Fn(Pos2) -> Pos2,
    ) {
        let (snap, reach) = (self.layout.snap, SNAP_PX / self.zoom);
        let (cw, ch) = self
            .engine
            .check_project()
            .map_or((0.0, 0.0), |m| (m.width as f32, m.height as f32));
        let shift = response.ctx.input(|i| i.modifiers.shift);
        let Some(tr) = self.transform.as_mut() else {
            return;
        };

        let (x0, y0, x1, y1) = tr.dst_rect;
        let box_rect = Rect::from_min_max(to_screen(Pos2::new(x0, y0)), to_screen(Pos2::new(x1, y1)));
        draw_dashed_rect(painter, box_rect, Color32::from_rgb(56, 189, 248));

        let corners = [
            (TransformHandle::TopLeft, box_rect.left_top()),
            (TransformHandle::TopRight, box_rect.right_top()),
            (TransformHandle::BottomLeft, box_rect.left_bottom()),
            (TransformHandle::BottomRight, box_rect.right_bottom()),
        ];

        for &(_, pos) in &corners {
            let hr = Rect::from_center_size(pos, Vec2::splat(9.0));
            painter.rect_filled(hr, 1.0, Color32::WHITE);
            painter.rect_stroke(
                hr,
                1.0,
                Stroke::new(1.5_f32, Color32::from_rgb(14, 165, 233)),
                egui::StrokeKind::Inside,
            );
        }

        if let Some(p) = response.hover_pos() {
            if corners.iter().any(|c| p.distance(c.1) <= 10.0) || on_outline(box_rect, p) {
                response.ctx.set_cursor_icon(CursorIcon::PointingHand);
            } else if box_rect.contains(p) {
                response.ctx.set_cursor_icon(CursorIcon::Move);
            }
        }

        let pointer = response.interact_pointer_pos();
        if response.drag_started_by(egui::PointerButton::Primary)
            && let Some(pos) = response.ctx.input(|i| i.pointer.press_origin()).or(pointer)
        {
            let mut hit = None;
            for &(handle, hpos) in &corners {
                if pos.distance(hpos) <= 10.0 {
                    hit = Some(handle);
                    break;
                }
            }
            if hit.is_none() && box_rect.contains(pos) {
                hit = Some(TransformHandle::Move);
            }
            if let Some(handle) = hit {
                tr.dragging = Some(handle);
                tr.drag_start_canvas = to_canvas(pos);
                tr.drag_start_dst = tr.dst_rect;
            }
        }
        if response.dragged_by(egui::PointerButton::Primary)
            && let (Some(handle), Some(pos)) = (tr.dragging, pointer)
        {
            let cur = to_canvas(pos);
            let dx = cur.x - tr.drag_start_canvas.x;
            let dy = cur.y - tr.drag_start_canvas.y;
            let (ox0, oy0, ox1, oy1) = tr.drag_start_dst;

            tr.dst_rect = if handle == TransformHandle::Move {
                let (mut dx, mut dy) = (dx, dy);
                if snap {
                    dx += snap_delta(ox0 + dx, ox1 + dx, cw, reach);
                    dy += snap_delta(oy0 + dy, oy1 + dy, ch, reach);
                }
                (ox0 + dx, oy0 + dy, ox1 + dx, oy1 + dy)
            } else {
                resize_rect(tr.drag_start_dst, handle, (dx, dy), !shift, snap.then_some((cw, ch, reach)))
            };

            if let Some(active) = self.engine.active.as_mut()
                && let Some(layer) = active.layers.get_mut(tr.layer_idx)
            {
                let (cw, ch) = (active.meta.width, active.meta.height);
                layer.transform_from(&tr.src, tr.src_rect, tr.dst_rect, cw, ch);
                active.composite_dirty = true;
                self.force_full_upload = true;
            }
        }
        if response.drag_stopped() {
            tr.dragging = None;
        }
    }

    fn handle_canvas_tool_interaction(
        &mut self,
        response: &egui::Response,
        painter: &egui::Painter,
        canvas_rect: Rect,
        cw: f32,
        ch: f32,
        to_canvas: &dyn Fn(Pos2) -> Pos2,
    ) {
        let pointer_pos = response.interact_pointer_pos();
        let alt_down = response.ctx.input(|i| i.modifiers.alt);
        let begins = response.drag_started_by(egui::PointerButton::Primary)
            || response.clicked_by(egui::PointerButton::Primary);

        if self.tool == ToolKind::Move && self.auto_select && begins
            && let Some(pos) = response.ctx.input(|i| i.pointer.press_origin()).or(pointer_pos)
        {
            let p = to_canvas(pos);
            let hit = self.engine.active.as_ref().and_then(|a| {
                a.layers.iter().rposition(|l| {
                    let (x, y) = (p.x.floor() as i32 - l.x, p.y.floor() as i32 - l.y);
                    l.visible && !l.locked && x >= 0 && y >= 0 && l.get_pixel(x as u32, y as u32)[3] > 0
                })
            });
            if let Some(idx) = hit {
                self.engine.set_active_layer(idx);
            }
        }
        let edits = !matches!(self.tool, ToolKind::Hand | ToolKind::Zoom | ToolKind::Eyedropper);
        if edits && self.engine.active.as_ref().and_then(|a| a.current_layer()).is_some_and(|l| l.locked) {
            if begins {
                self.set_status("The layer is locked", true);
            }
            return;
        }

        match self.tool {
            ToolKind::Move => {
                if response.drag_started_by(egui::PointerButton::Primary)
                    && let Some(pos) = pointer_pos
                {
                    if alt_down {
                        // Alt + Left-click + Drag duplicates the active layer!
                        if self.engine.duplicate_active_layer().is_ok() {
                            self.force_full_upload = true;
                            self.set_status("Duplicated layer (Alt+Drag)", false);
                        }
                    }
                    if !alt_down {
                        self.engine.push_undo_snapshot();
                    }
                    if let Some(active) = self.engine.active.as_ref()
                        && let Some(layer) = active.current_layer()
                    {
                        let start = response.ctx.input(|i| i.pointer.press_origin()).unwrap_or(pos);
                        self.move_dragging = Some((
                            active.active_layer,
                            layer.clone(),
                            to_canvas(start),
                            layer.content_bounds(),
                        ));
                    }
                }
                if response.dragged_by(egui::PointerButton::Primary)
                    && let Some(pos) = pointer_pos
                    && let Some((layer_idx, ref src, start_c, (x0, y0, x1, y1))) = self.move_dragging
                {
                    let cur = to_canvas(pos);
                    let (mut dx, mut dy) = (cur.x - start_c.x, cur.y - start_c.y);
                    if self.layout.snap {
                        let reach = SNAP_PX / self.zoom;
                        dx += snap_delta(x0 + dx, x1 + dx, cw, reach);
                        dy += snap_delta(y0 + dy, y1 + dy, ch, reach);
                    }
                    let (dx, dy) = (dx.round() as i32, dy.round() as i32);
                    if let Some(active) = self.engine.active.as_mut()
                        && let Some(layer) = active.layers.get_mut(layer_idx)
                    {
                        let (cw, ch) = (active.meta.width, active.meta.height);
                        *layer = src.clone();
                        layer.translate(dx, dy, cw, ch);
                        active.mark_dirty();
                        self.force_full_upload = true;
                    }
                }
                if response.drag_stopped() {
                    self.move_dragging = None;
                }
            }
            ToolKind::Brush | ToolKind::Eraser => {
                let erase = self.tool == ToolKind::Eraser;
                if response.drag_started_by(egui::PointerButton::Primary)
                    && let Some(pos) = pointer_pos
                {
                    let start = response.ctx.input(|i| i.pointer.press_origin()).unwrap_or(pos);
                    let cp = to_canvas(start);
                    if cp.x >= 0.0 && cp.y >= 0.0 && cp.x < cw && cp.y < ch {
                        self.engine.push_undo_snapshot();
                        if let Some(active) = self.engine.active.as_mut()
                            && let Some(layer) = active.current_layer_mut()
                            && let Some(rect) = layer.stamp_brush(
                                cp.x - layer.x as f32,
                                cp.y - layer.y as f32,
                                self.brush_size * 0.5,
                                self.fg_color,
                                self.brush_opacity,
                                self.brush_hardness,
                                erase,
                            )
                        {
                            if let Some(r) = active.current_layer().and_then(|l| l.to_canvas_rect(rect, cw as u32, ch as u32)) {
                                active.mark_dirty_rect(r);
                            }
                        }
                        self.is_painting = true;
                        self.last_paint_pos = Some(cp);
                    }
                } else if response.dragged_by(egui::PointerButton::Primary)
                    && self.is_painting
                    && let Some(pos) = pointer_pos
                {
                    let cp = to_canvas(pos);
                    let prev = self.last_paint_pos.unwrap_or(cp);
                    if let Some(active) = self.engine.active.as_mut()
                        && let Some(layer) = active.current_layer_mut()
                        && let Some(rect) = layer.draw_stroke(
                            prev.x - layer.x as f32,
                            prev.y - layer.y as f32,
                            cp.x - layer.x as f32,
                            cp.y - layer.y as f32,
                            self.brush_size * 0.5,
                            self.fg_color,
                            self.brush_opacity,
                            self.brush_hardness,
                            erase,
                        )
                    {
                        if let Some(r) = active.current_layer().and_then(|l| l.to_canvas_rect(rect, cw as u32, ch as u32)) {
                                active.mark_dirty_rect(r);
                            }
                    }
                    self.last_paint_pos = Some(cp);
                } else if response.clicked_by(egui::PointerButton::Primary)
                    && let Some(pos) = pointer_pos
                {
                    let cp = to_canvas(pos);
                    if cp.x >= 0.0 && cp.y >= 0.0 && cp.x < cw && cp.y < ch {
                        self.engine.push_undo_snapshot();
                        if let Some(active) = self.engine.active.as_mut()
                            && let Some(layer) = active.current_layer_mut()
                            && let Some(rect) = layer.stamp_brush(
                                cp.x - layer.x as f32,
                                cp.y - layer.y as f32,
                                self.brush_size * 0.5,
                                self.fg_color,
                                self.brush_opacity,
                                self.brush_hardness,
                                erase,
                            )
                        {
                            if let Some(r) = active.current_layer().and_then(|l| l.to_canvas_rect(rect, cw as u32, ch as u32)) {
                                active.mark_dirty_rect(r);
                            }
                        }
                    }
                }
                if response.drag_stopped() {
                    self.is_painting = false;
                    self.last_paint_pos = None;
                }
            }
            ToolKind::Fill => {
                if response.clicked_by(egui::PointerButton::Primary)
                    && let Some(pos) = pointer_pos
                {
                    let cp = to_canvas(pos);
                    if cp.x >= 0.0 && cp.y >= 0.0 && cp.x < cw && cp.y < ch {
                        self.engine.push_undo_snapshot();
                        if let Some(active) = self.engine.active.as_mut()
                            && let Some(layer) = active.current_layer_mut()
                        {
                            let count = layer.flood_fill_canvas(
                                cp.x as u32,
                                cp.y as u32,
                                self.fg_color,
                                self.fill_tolerance,
                                cw as u32,
                                ch as u32,
                            );
                            if count > 0 {
                                active.mark_dirty();
                                self.force_full_upload = true;
                            }
                        }
                    }
                }
            }
            ToolKind::Eyedropper => {
                if response.clicked_by(egui::PointerButton::Primary)
                    && let Some(pos) = pointer_pos
                {
                    let cp = to_canvas(pos);
                    if cp.x >= 0.0
                        && cp.y >= 0.0
                        && cp.x < cw
                        && cp.y < ch
                        && let Some(active) = self.engine.active.as_mut()
                    {
                        let w = active.meta.width as usize;
                        let buf = active.composite();
                        let idx = (cp.y as usize * w + cp.x as usize) * 4;
                        if idx + 3 < buf.len() {
                            self.fg_color = [buf[idx], buf[idx + 1], buf[idx + 2], 255];
                            self.set_status(
                                format!(
                                    "Sampled #{:02X}{:02X}{:02X}",
                                    self.fg_color[0], self.fg_color[1], self.fg_color[2]
                                ),
                                false,
                            );
                        }
                    }
                }
            }
            ToolKind::Rect | ToolKind::Ellipse => {
                if response.drag_started_by(egui::PointerButton::Primary)
                    && let Some(pos) = pointer_pos
                {
                    let start = response.ctx.input(|i| i.pointer.press_origin()).unwrap_or(pos);
                    self.shape_start = Some(to_canvas(start));
                    self.shape_current = Some(to_canvas(pos));
                } else if response.dragged_by(egui::PointerButton::Primary)
                    && let Some(pos) = pointer_pos
                {
                    self.shape_current = Some(to_canvas(pos));
                }
                if let (Some(s), Some(e)) = (self.shape_start, self.shape_current) {
                    let sr = Rect::from_two_pos(
                        canvas_rect.left_top() + s.to_vec2() * self.zoom,
                        canvas_rect.left_top() + e.to_vec2() * self.zoom,
                    );
                    let preview_color = Color32::from_rgba_unmultiplied(
                        self.fg_color[0],
                        self.fg_color[1],
                        self.fg_color[2],
                        180,
                    );
                    if self.tool == ToolKind::Rect {
                        painter.rect_stroke(
                            sr,
                            0.0,
                            Stroke::new(2.0_f32, preview_color),
                            egui::StrokeKind::Middle,
                        );
                    } else {
                        painter.add(egui::epaint::EllipseShape::stroke(
                            sr.center(),
                            sr.size() * 0.5,
                            Stroke::new(2.0_f32, preview_color),
                        ));
                    }
                }
                if response.drag_stopped()
                    && let (Some(s), Some(e)) = (self.shape_start.take(), self.shape_current.take())
                {
                    self.engine.push_undo_snapshot();
                    if let Some(active) = self.engine.active.as_mut()
                        && let Some(layer) = active.current_layer_mut()
                    {
                        let stroke_w = self.brush_size.max(1.0) as u32;
                        if self.tool == ToolKind::Rect {
                            layer.draw_rect(
                                s.x as i32 - layer.x,
                                s.y as i32 - layer.y,
                                e.x as i32 - layer.x,
                                e.y as i32 - layer.y,
                                self.fg_color,
                                self.shape_filled,
                                stroke_w,
                            );
                        } else {
                            layer.draw_ellipse(
                                s.x as i32 - layer.x,
                                s.y as i32 - layer.y,
                                e.x as i32 - layer.x,
                                e.y as i32 - layer.y,
                                self.fg_color,
                                self.shape_filled,
                                stroke_w,
                            );
                        }
                        active.mark_dirty();
                        self.force_full_upload = true;
                    }
                }
            }
            ToolKind::Zoom => {
                if response.clicked_by(egui::PointerButton::Primary) {
                    if alt_down {
                        self.zoom = (self.zoom / 1.25).max(0.05);
                    } else {
                        self.zoom = (self.zoom * 1.25).min(16.0);
                    }
                }
            }
            ToolKind::Hand => {}
        }
    }

    fn thumbnail(&mut self, ctx: &egui::Context, idx: usize) -> Option<egui::TextureId> {
        let active = self.engine.active.as_ref()?;
        let layer = active.layers.get(idx)?;
        if !self.thumbs_stale && let Some(t) = self.thumbs.get(&layer.id) {
            return Some(t.id());
        }
        let (cw, ch) = (active.meta.width as f32, active.meta.height as f32);
        let k = 40.0 / cw.max(ch);
        let (w, h) = (((cw * k) as usize).max(1), ((ch * k) as usize).max(1));
        let mut image = ColorImage::new([w, h], Color32::from_gray(200));
        for y in 0..h {
            for x in 0..w {
                let lx = (x as f32 / w as f32 * cw) as i32 - layer.x;
                let ly = (y as f32 / h as f32 * ch) as i32 - layer.y;
                let [r, g, b, a] = layer.get_pixel(lx as u32, ly as u32);
                let under = if (x / 5 + y / 5) % 2 == 0 { 205 } else { 160 };
                let mix = |c: u8| ((c as u32 * a as u32 + under * (255 - a as u32)) / 255) as u8;
                image.pixels[y * w + x] = Color32::from_rgb(mix(r), mix(g), mix(b));
            }
        }
        let tex = ctx.load_texture(format!("thumb-{}", layer.id), image, TextureOptions::NEAREST);
        let id = tex.id();
        self.thumbs.insert(layer.id.clone(), tex);
        Some(id)
    }

    fn render_layers_tab(&mut self, ui: &mut egui::Ui) {
        let Some(active) = self.engine.active.as_mut() else {
            return;
        };
        let current = active.active_layer;
        if let Some(cur) = active.layers.get_mut(current) {
            let mut op = cur.opacity * 100.0;
            let slider = egui::Slider::new(&mut op, 0.0..=100.0).suffix("%").max_decimals(0).text("Opacity");
            if ui.add_enabled(!cur.locked, slider).changed() {
                cur.opacity = op / 100.0;
                active.mark_dirty();
                self.force_full_upload = true;
            }
        }
        let locked = active.current_layer().is_some_and(|l| l.locked);
        let count = active.layers.len();
        let mut toggle_lock = None;
        ui.horizontal(|ui| {
            ui.label("Lock:");
            if icon_button(ui, Icon::Lock(locked), "Lock layer").clicked() {
                toggle_lock = Some(current);
            }
        });
        ui.separator();

        let (mut select, mut rename, mut visibility) = (None, None, None);
        let mut rows = Vec::with_capacity(count);
        egui::ScrollArea::vertical()
            .max_height(ui.available_height() - 34.0)
            .auto_shrink(false)
            .show(ui, |ui| {
                for idx in (0..count).rev() {
                    let thumb = self.thumbnail(ui.ctx(), idx);
                    let Some(layer) = self.engine.active.as_ref().and_then(|a| a.layers.get(idx)) else {
                        continue;
                    };
                    let (name, visible, locked) = (layer.name.clone(), layer.visible, layer.locked);
                    let (rect, row) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), 48.0),
                        Sense::click_and_drag(),
                    );
                    rows.push((idx, rect));
                    let fill = if idx == current {
                        ui.visuals().selection.bg_fill
                    } else {
                        ui.visuals().faint_bg_color
                    };
                    ui.painter().rect_filled(rect, 2.0, fill);
                    let cell = |x: f32| Rect::from_center_size(Pos2::new(x, rect.center().y), Vec2::splat(24.0));
                    let eye = ui.interact(cell(rect.left() + 16.0), ui.id().with(("eye", idx)), Sense::click())
                        .on_hover_text("Toggle visibility");
                    draw_icon(ui.painter(), eye.rect, Icon::Eye(visible), ui.visuals().text_color());
                    if eye.clicked() {
                        visibility = Some(idx);
                    }
                    if let Some(t) = thumb {
                        let size = self.thumbs.values().find(|h| h.id() == t).map_or(Vec2::splat(40.0), |h| h.size_vec2());
                        let at = Rect::from_center_size(Pos2::new(rect.left() + 52.0, rect.center().y), size);
                        ui.painter().image(t, at, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                    }
                    let lock = ui.interact(cell(rect.right() - 16.0), ui.id().with(("lock", idx)), Sense::click())
                        .on_hover_text("Lock layer");
                    draw_icon(ui.painter(), lock.rect, Icon::Lock(locked), ui.visuals().text_color());
                    if lock.clicked() {
                        toggle_lock = Some(idx);
                    }
                    let name_rect = Rect::from_min_max(
                        Pos2::new(rect.left() + 80.0, rect.top() + 12.0),
                        Pos2::new(rect.right() - 32.0, rect.bottom() - 12.0),
                    );
                    match self.editing_layer_name.as_mut() {
                        Some((edit, draft)) if *edit == idx => {
                            let field = ui.put(name_rect, egui::TextEdit::singleline(draft));
                            field.request_focus();
                            if ui.input(|i| i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Escape))
                                || field.clicked_elsewhere()
                            {
                                rename = Some((idx, draft.trim().to_string()));
                            }
                        }
                        _ => {
                            ui.painter().with_clip_rect(name_rect).text(
                                name_rect.left_center(),
                                egui::Align2::LEFT_CENTER,
                                &name,
                                egui::FontId::proportional(13.0),
                                ui.visuals().text_color(),
                            );
                        }
                    }
                    if row.clicked() {
                        select = Some(idx);
                    }
                    if row.double_clicked() {
                        self.editing_layer_name = Some((idx, name));
                    }
                    if row.drag_started() {
                        self.drag_layer = Some(idx);
                    }
                    if self.drag_layer.is_some() && (row.dragged() || row.drag_stopped()) {
                        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                    }
                    ui.add_space(2.0);
                }
            });
        self.thumbs_stale = false;
        #[cfg(test)]
        {
            self.row_rects = rows.iter().map(|r| r.1).collect();
        }

        // The dragged row lands on whichever row the pointer is over.
        if let Some(from) = self.drag_layer
            && let Some(p) = ui.input(|i| i.pointer.interact_pos())
        {
            let target = rows.iter().min_by(|a, b| {
                (a.1.center().y - p.y).abs().total_cmp(&(b.1.center().y - p.y).abs())
            });
            if let Some(&(to, rect)) = target {
                if to != from {
                    let y = if to > from { rect.top() } else { rect.bottom() };
                    ui.painter().hline(rect.x_range(), y, Stroke::new(2.0_f32, Color32::from_rgb(56, 189, 248)));
                }
                if ui.input(|i| i.pointer.any_released()) {
                    if self.engine.move_layer(from, to).is_ok() {
                        self.force_full_upload = true;
                    }
                    self.drag_layer = None;
                }
            }
        }
        if let Some(idx) = select {
            self.engine.set_active_layer(idx);
            self.force_full_upload = true;
        }
        if let Some(idx) = toggle_lock {
            self.engine.toggle_lock(idx);
            self.force_full_upload = true;
        }
        if let Some(a) = self.engine.active.as_mut() {
            if let Some(idx) = visibility {
                a.layers[idx].visible = !a.layers[idx].visible;
                a.mark_dirty();
                self.force_full_upload = true;
            }
            if let Some((idx, name)) = rename {
                if !name.is_empty() && idx < a.layers.len() {
                    a.layers[idx].name = name;
                    a.dirty = true;
                }
                self.editing_layer_name = None;
            }
        }

        ui.separator();
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let mut result = Ok(());
            if icon_button(ui, Icon::Trash, "Delete layer (Delete)").clicked() {
                result = self.engine.delete_active_layer();
            }
            if icon_button(ui, Icon::Plus, "New layer").clicked() {
                result = self.engine.add_layer(None).map(|_| ());
            }
            if icon_button(ui, Icon::Duplicate, "Duplicate layer (Ctrl+J)").clicked() {
                result = self.engine.duplicate_active_layer().map(|_| ());
            }
            if icon_button(ui, Icon::Clear, "Clear layer").clicked() {
                result = self.engine.clear_active_layer();
            }
            if let Err(e) = result {
                self.set_status(e.to_string(), true);
            }
            self.force_full_upload |= ui.input(|i| i.pointer.any_released());
        });
    }

    fn render_adjustments_tab(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;
        changed |= ui
            .add(egui::Slider::new(&mut self.adjustments.brightness, -100.0..=100.0).text("Bright"))
            .changed();
        changed |= ui
            .add(egui::Slider::new(&mut self.adjustments.contrast, -100.0..=100.0).text("Contrast"))
            .changed();
        changed |= ui
            .add(egui::Slider::new(&mut self.adjustments.saturation, -100.0..=100.0).text("Sat"))
            .changed();
        ui.horizontal(|ui| {
            changed |= ui
                .checkbox(&mut self.adjustments.grayscale, "Grayscale")
                .changed();
            changed |= ui.checkbox(&mut self.adjustments.invert, "Invert").changed();
        });
        changed |= ui
            .add(egui::Slider::new(&mut self.adjustments.hue, -180.0..=180.0).text("Hue"))
            .changed();
        changed |= ui
            .add(egui::Slider::new(&mut self.adjustments.posterize, 0..=16).text("Posterize"))
            .on_hover_text("Levels per channel (0 or 1: off)")
            .changed();
        changed |= ui
            .add(egui::Slider::new(&mut self.adjustments.threshold, 0..=255).text("Threshold"))
            .on_hover_text("0: off")
            .changed();
        changed |= ui
            .add(egui::Slider::new(&mut self.blur_radius, 0..=8).text("Blur"))
            .changed();

        if changed {
            let adj = self.adjustments.clone();
            self.engine.update_live_preview(&adj, self.blur_radius);
            self.force_full_upload = true;
        }

        let has_preview = !self.adjustments.is_neutral() || self.blur_radius > 0;
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    has_preview,
                    egui::Button::new(RichText::new("Commit").strong()),
                )
                .clicked()
            {
                self.engine.commit_live_preview();
                self.adjustments = Adjustments::default();
                self.blur_radius = 0;
                self.force_full_upload = true;
                self.set_status("Adjustments committed", false);
            }
            if ui
                .add_enabled(has_preview, egui::Button::new("Reset"))
                .clicked()
            {
                self.engine.cancel_live_preview();
                self.adjustments = Adjustments::default();
                self.blur_radius = 0;
                self.force_full_upload = true;
                self.set_status("Preview reset", false);
            }
        });
    }

    fn render_status_bar(&self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("ps_status_bar")
            .frame(
                egui::Frame::side_top_panel(&ctx.style())
                    .fill(if self.layout.dark_mode {
                        Color32::from_rgb(48, 48, 48)
                    } else {
                        Color32::from_rgb(225, 225, 225)
                    })
                    .inner_margin(egui::Margin::symmetric(8, 3)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if self.screen == Screen::Editor
                        && let Some(a) = &self.engine.active
                    {
                        ui.label(RichText::new(format!("{:.1}%", self.zoom * 100.0)).monospace().size(11.5));
                        ui.separator();
                        ui.label(
                            RichText::new(format!("{}×{} px  RGBA/8", a.meta.width, a.meta.height))
                                .weak()
                                .size(11.5),
                        );
                        ui.separator();
                    }

                    let color = if self.status_is_error {
                        Color32::from_rgb(239, 68, 68)
                    } else {
                        ui.visuals().text_color()
                    };
                    ui.colored_label(color, RichText::new(&self.status_message).size(11.5));

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if let Some(saved) = &self.last_saved_label {
                            ui.colored_label(
                                Color32::from_rgb(34, 197, 94),
                                RichText::new(saved).size(11.5),
                            );
                        }
                    });
                });
            });
    }

    fn render_dialogs(&mut self, ctx: &egui::Context) {
        let dialog = self.dialog.clone();
        match dialog {
            Dialog::None => {}
            Dialog::ConfirmCloseProject { then } => {
                egui::Window::new("Confirm Close Project")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                    .show(ctx, |ui| {
                        let name = self
                            .engine
                            .check_project()
                            .map(|m| m.name.clone())
                            .unwrap_or_else(|| "current project".into());
                        ui.label(format!("Are you sure you want to close \"{name}\"?"));
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            if ui.button(RichText::new("Continue").strong()).clicked() {
                                self.dialog = Dialog::SavePrompt { then };
                            }
                            if ui.button("Cancel").clicked() {
                                self.dialog = Dialog::None;
                            }
                        });
                    });
            }
            Dialog::SavePrompt { then } => {
                egui::Window::new("Save Changes?")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                    .show(ctx, |ui| {
                        ui.label("Do you want to save your project before closing?");
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            if ui.button(RichText::new("Save & Close").strong()).clicked() {
                                self.dialog = Dialog::None;
                                self.perform_retire_project(true, then, ctx);
                            }
                            if ui.button("Don't Save").clicked() {
                                self.dialog = Dialog::None;
                                self.perform_retire_project(false, then, ctx);
                            }
                            if ui.button("Cancel").clicked() {
                                self.dialog = Dialog::None;
                            }
                        });
                    });
            }
            Dialog::ConfirmCloseApp => {
                egui::Window::new("Close Photorust?")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                    .show(ctx, |ui| {
                        ui.label("Are you sure you want to exit Photorust?");
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            if ui.button(RichText::new("Confirm Close").strong()).clicked() {
                                if self.engine.check_project().is_some() {
                                    self.dialog = Dialog::ConfirmCloseProject {
                                        then: AfterClose::Exit,
                                    };
                                } else {
                                    self.dialog = Dialog::None;
                                    self.perform_stop_engine_and_exit(ctx);
                                }
                            }
                            if ui.button("Cancel").clicked() {
                                self.dialog = Dialog::None;
                            }
                        });
                    });
            }
            Dialog::DeleteProject { id, name } => {
                egui::Window::new("Delete Project")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                    .show(ctx, |ui| {
                        ui.label(format!(
                            "Permanently delete \"{name}\"? This cannot be undone."
                        ));
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            if ui
                                .button(
                                    RichText::new("Delete")
                                        .color(Color32::from_rgb(239, 68, 68))
                                        .strong(),
                                )
                                .clicked()
                            {
                                match self.engine.projects.delete_project(&id) {
                                    Ok(()) => {
                                        self.refresh_projects();
                                        self.set_status(format!("Deleted \"{name}\""), false);
                                    }
                                    Err(e) => self.set_status(e.to_string(), true),
                                }
                                self.dialog = Dialog::None;
                            }
                            if ui.button("Cancel").clicked() {
                                self.dialog = Dialog::None;
                            }
                        });
                    });
            }
            Dialog::RenameProject { id, mut name } => {
                egui::Window::new("Rename Project")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                    .show(ctx, |ui| {
                        ui.add(egui::TextEdit::singleline(&mut name).desired_width(260.0));
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            if ui.button(RichText::new("Rename").strong()).clicked() {
                                if !name.trim().is_empty() {
                                    match self.engine.projects.rename_project(&id, &name) {
                                        Ok(_) => {
                                            self.refresh_projects();
                                            self.set_status("Project renamed", false);
                                        }
                                        Err(e) => self.set_status(e.to_string(), true),
                                    }
                                }
                                self.dialog = Dialog::None;
                            } else {
                                self.dialog = Dialog::RenameProject {
                                    id: id.clone(),
                                    name: name.clone(),
                                };
                            }
                            if ui.button("Cancel").clicked() {
                                self.dialog = Dialog::None;
                            }
                        });
                    });
            }
        }
    }
}

impl eframe::App for PhotoRustApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            if matches!(self.dialog, Dialog::None) {
                self.dialog = Dialog::ConfirmCloseApp;
            }
        }

        // Keep GUI zoom strictly locked at 1.0 (Ctrl+/- only zooms the canvas image!)
        if (ctx.zoom_factor() - 1.0).abs() > 0.001 {
            ctx.set_zoom_factor(1.0);
        }

        self.poll_file_dialog(ctx);
        // Space would otherwise "click" whichever button was used last.
        if !ctx.wants_keyboard_input()
            && ctx.input(|i| i.key_down(egui::Key::Space))
            && let Some(id) = ctx.memory(|m| m.focused())
        {
            ctx.memory_mut(|m| m.surrender_focus(id));
        }
        self.handle_dropped_files(ctx);
        self.handle_clipboard_keys(ctx);
        self.handle_shortcuts(ctx);
        // Another edit may have committed the preview; the sliders must then return to zero.
        if !self.engine.active.as_ref().is_some_and(|a| a.has_live_preview())
            && (!self.adjustments.is_neutral() || self.blur_radius > 0)
        {
            self.adjustments = Adjustments::default();
            self.blur_radius = 0;
        }

        match self.screen {
            Screen::Projects => self.render_projects_screen(ctx),
            Screen::CanvasPicker => self.render_canvas_picker(ctx),
            Screen::Editor => self.render_editor_screen(ctx),
        }

        self.render_dialogs(ctx);
    }
}

fn apply_photoshop_theme(ctx: &egui::Context, dark: bool) {
    if dark {
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = Color32::from_rgb(56, 56, 56);
        visuals.window_fill = Color32::from_rgb(50, 50, 50);
        visuals.faint_bg_color = Color32::from_rgb(66, 66, 66);
        visuals.extreme_bg_color = Color32::from_rgb(40, 40, 40);
        visuals.selection.bg_fill = Color32::from_rgb(72, 92, 118);
        visuals.widgets.noninteractive.bg_fill = Color32::from_rgb(58, 58, 58);
        visuals.widgets.inactive.bg_fill = Color32::from_rgb(72, 72, 72);
        visuals.widgets.hovered.bg_fill = Color32::from_rgb(86, 86, 86);
        visuals.widgets.active.bg_fill = Color32::from_rgb(98, 98, 98);
        visuals.interact_cursor = Some(CursorIcon::PointingHand);
        ctx.set_visuals(visuals);
    } else {
        let mut visuals = egui::Visuals::light();
        visuals.interact_cursor = Some(CursorIcon::PointingHand);
        ctx.set_visuals(visuals);
    }
}

fn draw_tool_button_bg(ui: &egui::Ui, rect: Rect, active: bool, hovered: bool) {
    let fill = if active {
        Color32::from_rgb(42, 42, 42)
    } else if hovered {
        ui.visuals().widgets.hovered.bg_fill
    } else {
        Color32::TRANSPARENT
    };
    let stroke_color = if active {
        Color32::from_rgb(56, 189, 248)
    } else if hovered {
        Color32::from_gray(120)
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, 4.0, fill);
    ui.painter().rect_stroke(
        rect,
        4.0,
        Stroke::new(1.0_f32, stroke_color),
        egui::StrokeKind::Inside,
    );
}

fn draw_group_chevron(painter: &egui::Painter, rect: Rect) {
    let c = Pos2::new(rect.right() - 4.0, rect.bottom() - 4.0);
    let pts = vec![
        Pos2::new(c.x - 3.5, c.y + 1.5),
        Pos2::new(c.x + 1.5, c.y + 1.5),
        Pos2::new(c.x + 1.5, c.y - 3.5),
    ];
    painter.add(egui::Shape::convex_polygon(
        pts,
        Color32::from_gray(190),
        Stroke::NONE,
    ));
}

fn draw_tool_icon(painter: &egui::Painter, rect: Rect, tool: ToolKind, active: bool) {
    let col = if active {
        Color32::WHITE
    } else {
        Color32::from_gray(205)
    };
    let s = Stroke::new(1.7_f32, col);
    let c = rect.center();

    match tool {
        ToolKind::Move => {
            // 4-way arrow cursor
            painter.line_segment([c + Vec2::new(-8.0, 0.0), c + Vec2::new(8.0, 0.0)], s);
            painter.line_segment([c + Vec2::new(0.0, -8.0), c + Vec2::new(0.0, 8.0)], s);
            painter.line_segment([c + Vec2::new(-8.0, 0.0), c + Vec2::new(-5.0, -3.0)], s);
            painter.line_segment([c + Vec2::new(-8.0, 0.0), c + Vec2::new(-5.0, 3.0)], s);
            painter.line_segment([c + Vec2::new(8.0, 0.0), c + Vec2::new(5.0, -3.0)], s);
            painter.line_segment([c + Vec2::new(8.0, 0.0), c + Vec2::new(5.0, 3.0)], s);
            painter.line_segment([c + Vec2::new(0.0, -8.0), c + Vec2::new(-3.0, -5.0)], s);
            painter.line_segment([c + Vec2::new(0.0, -8.0), c + Vec2::new(3.0, -5.0)], s);
            painter.line_segment([c + Vec2::new(0.0, 8.0), c + Vec2::new(-3.0, 5.0)], s);
            painter.line_segment([c + Vec2::new(0.0, 8.0), c + Vec2::new(3.0, 5.0)], s);
        }
        ToolKind::Brush => {
            painter.line_segment(
                [c + Vec2::new(-7.0, 7.0), c + Vec2::new(6.0, -6.0)],
                Stroke::new(2.5_f32, col),
            );
            painter.circle_filled(c + Vec2::new(-6.5, 6.5), 3.0, col);
        }
        ToolKind::Eraser => {
            let pts = vec![
                c + Vec2::new(-7.5, 2.0),
                c + Vec2::new(1.0, -6.5),
                c + Vec2::new(7.5, 0.0),
                c + Vec2::new(-1.0, 8.5),
            ];
            painter.add(egui::Shape::closed_line(pts, s));
        }
        ToolKind::Fill => {
            let bucket = vec![
                c + Vec2::new(-7.0, 0.0),
                c + Vec2::new(0.0, -7.0),
                c + Vec2::new(7.0, 0.0),
                c + Vec2::new(0.0, 7.0),
            ];
            painter.add(egui::Shape::closed_line(bucket, s));
            painter.circle_filled(c + Vec2::new(7.5, 6.5), 2.3, col);
        }
        ToolKind::Eyedropper => {
            painter.line_segment([c + Vec2::new(-7.0, 7.0), c + Vec2::new(5.0, -5.0)], s);
            painter.circle_filled(c + Vec2::new(6.0, -6.0), 3.0, col);
        }
        ToolKind::Rect => {
            let r = Rect::from_center_size(c, Vec2::new(15.0, 11.0));
            painter.rect_stroke(r, 1.0, s, egui::StrokeKind::Inside);
        }
        ToolKind::Ellipse => {
            painter.circle_stroke(c, 7.0, s);
        }
        ToolKind::Hand => {
            let r = Rect::from_center_size(c + Vec2::new(0.0, 2.0), Vec2::new(11.0, 10.0));
            painter.rect_stroke(r, 3.0, s, egui::StrokeKind::Inside);
            painter.line_segment([c + Vec2::new(-4.0, -3.0), c + Vec2::new(-4.0, -8.0)], s);
            painter.line_segment([c + Vec2::new(0.0, -3.0), c + Vec2::new(0.0, -9.0)], s);
            painter.line_segment([c + Vec2::new(4.0, -3.0), c + Vec2::new(4.0, -7.0)], s);
        }
        ToolKind::Zoom => {
            painter.circle_stroke(c + Vec2::new(-2.0, -2.0), 5.5, s);
            painter.line_segment(
                [c + Vec2::new(2.0, 2.0), c + Vec2::new(7.5, 7.5)],
                Stroke::new(2.2_f32, col),
            );
        }
    }
}

fn draw_dashed_rect(painter: &egui::Painter, rect: Rect, color: Color32) {
    let s = Stroke::new(1.5_f32, color);
    let dash = 6.0_f32;
    let gap = 4.0_f32;
    draw_dashed_line(painter, rect.left_top(), rect.right_top(), dash, gap, s);
    draw_dashed_line(painter, rect.right_top(), rect.right_bottom(), dash, gap, s);
    draw_dashed_line(painter, rect.right_bottom(), rect.left_bottom(), dash, gap, s);
    draw_dashed_line(painter, rect.left_bottom(), rect.left_top(), dash, gap, s);
}

fn draw_dashed_line(
    painter: &egui::Painter,
    a: Pos2,
    b: Pos2,
    dash: f32,
    gap: f32,
    stroke: Stroke,
) {
    let delta = b - a;
    let len = delta.length();
    if len <= 0.1 {
        return;
    }
    let dir = delta / len;
    let mut t = 0.0;
    while t < len {
        let end = (t + dash).min(len);
        painter.line_segment([a + dir * t, a + dir * end], stroke);
        t += dash + gap;
    }
}

fn draw_rulers(
    painter: &egui::Painter,
    full_rect: Rect,
    thickness: f32,
    canvas_rect: Rect,
    zoom: f32,
) {
    let bg = Color32::from_rgb(46, 46, 46);
    let tick_col = Color32::from_gray(170);
    let border = Stroke::new(1.0_f32, Color32::from_gray(30));

    let corner = Rect::from_min_size(full_rect.min, Vec2::splat(thickness));
    let top_bar = Rect::from_min_max(
        Pos2::new(full_rect.left() + thickness, full_rect.top()),
        Pos2::new(full_rect.right(), full_rect.top() + thickness),
    );
    let left_bar = Rect::from_min_max(
        Pos2::new(full_rect.left(), full_rect.top() + thickness),
        Pos2::new(full_rect.left() + thickness, full_rect.bottom()),
    );

    painter.rect_filled(corner, 0.0, bg);
    painter.rect_filled(top_bar, 0.0, bg);
    painter.rect_filled(left_bar, 0.0, bg);

    let candidates: &[f32] = &[10.0, 25.0, 50.0, 100.0, 200.0, 500.0];
    let step = candidates
        .iter()
        .copied()
        .find(|&s| s * zoom >= 64.0)
        .unwrap_or(500.0);

    // Top horizontal ruler ticks
    let min_x = ((top_bar.left() - canvas_rect.left()) / zoom / step).floor() as i32;
    let max_x = ((top_bar.right() - canvas_rect.left()) / zoom / step).ceil() as i32;
    for i in min_x..=max_x {
        let px = i as f32 * step;
        let sx = canvas_rect.left() + px * zoom;
        if sx < top_bar.left() || sx > top_bar.right() {
            continue;
        }
        painter.line_segment(
            [Pos2::new(sx, top_bar.bottom() - 9.0), Pos2::new(sx, top_bar.bottom())],
            Stroke::new(1.0_f32, tick_col),
        );
        painter.text(
            Pos2::new(sx + 2.0, top_bar.top() + 2.0),
            egui::Align2::LEFT_TOP,
            format!("{:.0}", px),
            egui::FontId::monospace(13.0),
            tick_col,
        );
    }

    // Left vertical ruler ticks
    let min_y = ((left_bar.top() - canvas_rect.top()) / zoom / step).floor() as i32;
    let max_y = ((left_bar.bottom() - canvas_rect.top()) / zoom / step).ceil() as i32;
    for i in min_y..=max_y {
        let py = i as f32 * step;
        let sy = canvas_rect.top() + py * zoom;
        if sy < left_bar.top() || sy > left_bar.bottom() {
            continue;
        }
        painter.line_segment(
            [Pos2::new(left_bar.right() - 9.0, sy), Pos2::new(left_bar.right(), sy)],
            Stroke::new(1.0_f32, tick_col),
        );
        painter.text(
            Pos2::new(left_bar.left() + 1.0, sy + 1.0),
            egui::Align2::LEFT_TOP,
            format!("{:.0}", py),
            egui::FontId::monospace(13.0),
            tick_col,
        );
    }

    painter.line_segment([top_bar.left_bottom(), top_bar.right_bottom()], border);
    painter.line_segment([left_bar.right_top(), left_bar.right_bottom()], border);
}

fn draw_checkerboard(painter: &egui::Painter, rect: Rect, tile: f32) {
    let light = Color32::from_gray(205);
    let dark = Color32::from_gray(165);
    painter.rect_filled(rect, 0.0, light);

    let cols = (rect.width() / tile).ceil() as i32;
    let rows = (rect.height() / tile).ceil() as i32;
    for r in 0..rows {
        for c in 0..cols {
            if (r + c) % 2 == 1 {
                let min = Pos2::new(rect.left() + c as f32 * tile, rect.top() + r as f32 * tile);
                let max = Pos2::new(
                    (min.x + tile).min(rect.right()),
                    (min.y + tile).min(rect.bottom()),
                );
                painter.rect_filled(Rect::from_min_max(min, max), 0.0, dark);
            }
        }
    }
}

fn extract_partial_image(full_rgba: &[u8], full_w: usize, rect: DirtyRect) -> ColorImage {
    let pw = rect.width() as usize;
    let ph = rect.height() as usize;
    let mut pixels = Vec::with_capacity(pw * ph * 4);
    for y in rect.y0..=rect.y1 {
        let start = ((y as usize) * full_w + rect.x0 as usize) * 4;
        let end = start + pw * 4;
        if end <= full_rgba.len() {
            pixels.extend_from_slice(&full_rgba[start..end]);
        }
    }
    ColorImage::from_rgba_unmultiplied([pw, ph], &pixels)
}

fn run_open_dialog() -> Option<PathBuf> {
    let start_dir = dirs::picture_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."));

    if let Ok(out) = Command::new("kdialog")
        .arg("--getopenfilename")
        .arg(&start_dir)
        .arg("Images (*.png *.jpg *.jpeg)")
        .arg("--title")
        .arg("Import Image")
        .output()
        && out.status.success()
    {
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !s.is_empty() {
            return Some(PathBuf::from(s));
        }
    }

    if let Ok(out) = Command::new("zenity")
        .arg("--file-selection")
        .arg("--title=Import Image")
        .arg("--file-filter=Images | *.png *.jpg *.jpeg")
        .output()
        && out.status.success()
    {
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !s.is_empty() {
            return Some(PathBuf::from(s));
        }
    }

    None
}

fn run_save_dialog(start_path: &PathBuf) -> Option<PathBuf> {
    if let Ok(out) = Command::new("kdialog")
        .arg("--getsavefilename")
        .arg(start_path)
        .arg("PNG Image (*.png);;JPEG Image (*.jpg *.jpeg)")
        .arg("--title")
        .arg("Export Image")
        .output()
        && out.status.success()
    {
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !s.is_empty() {
            return Some(PathBuf::from(s));
        }
    }

    if let Ok(out) = Command::new("zenity")
        .arg("--file-selection")
        .arg("--save")
        .arg("--confirm-overwrite")
        .arg("--title=Export Image")
        .arg(format!("--filename={}", start_path.display()))
        .output()
        && out.status.success()
    {
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !s.is_empty() {
            return Some(PathBuf::from(s));
        }
    }

    None
}

#[cfg(test)]
#[path = "gui_tests.rs"]
mod tests;
