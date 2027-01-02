//! Edits as data: what agents send, run on the same engine the GUI uses. No GUI code.
use std::path::{Path, PathBuf};

use image::RgbaImage;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::canvas::{CanvasSpec, composite_layers};
use crate::engine::{ActiveProject, RustEngine};
use crate::filters::Filter;
use crate::style::BlendMode;

#[derive(Debug, Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    Rect,
    Ellipse,
}

fn black() -> [u8; 4] {
    [0, 0, 0, 255]
}

#[derive(Debug, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    Create { name: String, width: u32, height: u32, #[serde(default)] background: [u8; 4] },
    /// Exactly one of `path` (an image or PSD) and `project_id`.
    Open { path: Option<PathBuf>, project_id: Option<String> },
    Save { #[serde(default)] overwrite: bool },
    Export { path: PathBuf, quality: Option<u8>, #[serde(default)] progressive: bool, #[serde(default)] overwrite: bool },
    /// Back to the last save, or to the file as opened.
    Revert {},
    /// Corners run top left, top right, bottom right, bottom left.
    Distort { corners: [(f32, f32); 4] },
    TransformSelection { corners: [(f32, f32); 4] },
    DuplicateDocument {},
    ToggleLastState {},
    SaveCopy { path: PathBuf, quality: Option<u8>, #[serde(default)] overwrite: bool },
    State {},
    /// Writes a PNG of the canvas, or of one layer.
    Preview { path: PathBuf, layer: Option<String>, max_dim: Option<u32>, #[serde(default)] overwrite: bool },
    AddLayer { name: Option<String>, above: Option<String> },
    DeleteLayer { layer: String },
    /// `to` counts from the bottom, which is 0.
    MoveLayer { layer: String, to: usize },
    SetLocked { layer: String, locked: bool },
    /// `opacity` from 0 to 1.
    SetOpacity { layer: String, opacity: f32 },
    SetBlendMode { layer: String, mode: BlendMode },
    /// Weakens the last pixel edit of the active layer; `opacity` from 0 to 1.
    Fade { opacity: f32, #[serde(default)] mode: BlendMode },
    /// Keeps the document as it is now; replies with the snapshot's `name`.
    Snapshot {},
    RestoreSnapshot { name: String },
    /// Selects a box of canvas pixels; `x1` and `y1` are outside it.
    SelectRect { x0: i32, y0: i32, x1: i32, y1: i32 },
    SelectAll {},
    /// Brings back what the last deselect dropped.
    Reselect {},
    /// `by` in pixels, 1 to 100.
    ModifySelection { how: crate::edit_ops::Modify, by: u32 },
    /// Adds touching pixels of alike color, or with `similar` all of them.
    GrowSelection { #[serde(default)] similar: bool },
    StrokeSelection { width: u32, color: [u8; 3] },
    CropToSelection {},
    /// Rebuilds the selection on the active layer from the rest of it.
    ContentAwareFill {},
    LastFilter {},
    Trim {},
    RevealAll {},
    Deselect {},
    InvertSelection {},
    /// Selects what is joined to the pixels under a brush of `radius` at `points`.
    /// `add` keeps the present selection too.
    QuickSelect { points: Vec<(f32, f32)>, radius: f32, tolerance: Option<u8>, #[serde(default)] add: bool, #[serde(default)] sample_all: bool, #[serde(default)] enhance_edge: bool },
    /// Selects the subject inside a box of canvas pixels.
    ObjectSelect { x0: i32, y0: i32, x1: i32, y1: i32 },
    /// A painted Camera Raw mask with its adjustments.
    BrushAdjust { layer: String, mask: crate::brush_mask::BrushMask },
    /// Liquify brush strokes on the active layer.
    Liquify { strokes: Vec<crate::liquify::Stroke> },
    /// Bends the active layer so that what is under each pin's first point
    /// moves to its second.
    PuppetWarp { pins: Vec<crate::puppet::Pin> },
    /// Starts recording an action.
    ActionRecord {},
    ActionStop { name: String },
    ActionPlay { name: String },
    ExportPdf { path: PathBuf, #[serde(default)] overwrite: bool },
    /// A page for every picture in the folder `from`.
    PdfPresentation { from: PathBuf, path: PathBuf, #[serde(default)] overwrite: bool },
    /// Converts every picture in `from` into `to`; existing files are kept.
    ProcessImages { from: PathBuf, to: PathBuf, format: String, max_side: Option<u32> },
    AddSlice { x0: i32, y0: i32, x1: i32, y1: i32 },
    ClearSlices {},
    ExportSlices { to: PathBuf },
    /// Keeps the selection, or the whole active layer, as the pattern.
    DefinePattern {},
    /// Fills the active layer with the pattern.
    FillPattern {},
    /// Removes the color from every layer.
    Grayscale {},
    /// Black & White with sliders chosen from the picture.
    AutoBlackWhite {},
    /// Maps the active layer's colors through a 3D .cube file.
    ColorLookup { path: PathBuf },
    /// Straightens the area between four corners, clockwise from the top left.
    PerspectiveCrop { corners: [(f32, f32); 4] },
    /// Replaces the work path. An anchor is `{"point":[x,y],"in":[x,y],"out":[x,y]}`;
    /// without `in` or `out` that side is straight.
    SetPath { anchors: Vec<crate::path::Anchor>, #[serde(default)] closed: bool },
    ClearPath {},
    /// Records one frame per edit from now on; also resumes.
    TimelapseStart {},
    TimelapsePause {},
    /// Writes the recorded frames as an MP4; `speed` 1 shows 5 edits a second.
    ExportTimelapse { path: PathBuf, speed: Option<f32>, #[serde(default)] overwrite: bool },
    /// Selects the inside of the work path.
    PathToSelection {},
    /// Keeps the selection as an alpha channel; replies with its `name`.
    SaveSelection { #[serde(default)] name: Option<String> },
    LoadSelection { name: String },
    DeleteChannel { name: String },
    /// Paints a gradient on the active layer from one canvas point to another.
    Gradient {
        from: [f32; 2],
        to: [f32; 2],
        stops: Vec<crate::gradient::Stop>,
        #[serde(default)]
        style: crate::gradient::GradientStyle,
        #[serde(default)]
        smoothness: f32,
    },
    /// Paints a random gradient; the same seed gives the same colours.
    NoiseGradient {
        from: [f32; 2],
        to: [f32; 2],
        seed: u32,
        roughness: f32,
        #[serde(default)]
        any_color: bool,
        #[serde(default)]
        transparency: bool,
    },
    /// A type layer with its top left corner at `x`, `y`. With `box` (width and
    /// height) the lines wrap inside it.
    AddText {
        text: String,
        x: f32,
        y: f32,
        size: f32,
        #[serde(default = "black")]
        color: [u8; 4],
        #[serde(default, rename = "box")]
        boxed: Option<[f32; 2]>,
    },
    /// A brush or eraser stroke through canvas points on the active layer.
    PaintStroke {
        points: Vec<[f32; 2]>,
        size: f32,
        #[serde(default)]
        color: [u8; 4],
        #[serde(default)]
        hardness: f32,
        #[serde(default = "full")]
        opacity: f32,
        #[serde(default = "full")]
        flow: f32,
        #[serde(default)]
        smoothing: f32,
        #[serde(default)]
        square: bool,
        #[serde(default)]
        erase: bool,
    },
    /// Clone Stamp, or the Healing Brush when `heal` is set: paints along `points`
    /// with pixels copied from around `source`, all in canvas pixels.
    CloneStroke {
        source: [f32; 2],
        points: Vec<[f32; 2]>,
        size: f32,
        #[serde(default)]
        hardness: f32,
        #[serde(default)]
        heal: bool,
    },
    /// Bends the active layer: 16 control points in canvas pixels, row by row
    /// from the top left of its picture.
    Warp { points: Vec<[f32; 2]> },
    /// Levels on the active layer's mask.
    LevelsMask { black: u8, gamma: u16, white: u8 },
    /// Masks the active layer, showing the selection or else everything.
    AddMask {},
    /// Refines the selection, or else the layer's mask.
    SelectAndMask { smooth: u32, feather: u32, contrast: u32, shift: i32, to_mask: bool },
    /// Selects or masks by how close the active layer's pixels are to a color.
    ColorRange { color: [u8; 3], fuzziness: u32, to_mask: bool },
    /// A filter on the active layer's mask.
    FilterMask { filter: Filter },
    /// Turns the active layer clockwise.
    RotateLayer { degrees: f32 },
    SaveAdjustmentPreset { #[serde(default)] name: Option<String> },
    ApplyAdjustmentPreset { name: String },
    DeleteAdjustmentPreset { name: String },
    /// Returns a group to Pass Through.
    SetPassThrough { layer: String },
    /// Puts the layer into a new group.
    GroupLayer { layer: String },
    /// Corners in canvas pixels.
    DrawShape {
        layer: String,
        shape: Shape,
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
        color: [u8; 4],
        #[serde(default)]
        filled: bool,
        stroke: Option<u32>,
    },
    /// Edit > Fill on a layer, inside the selection; `opacity` from 0 to 1.
    Fill {
        layer: String,
        color: [u8; 3],
        #[serde(default = "full")]
        opacity: f32,
        #[serde(default)]
        mode: BlendMode,
        #[serde(default)]
        preserve_transparency: bool,
    },
    /// `position` in canvas pixels from the left (vertical) or top.
    AddGuide { vertical: bool, position: i32 },
    ClearGuides {},
    MoveGuide { index: usize, position: i32 },
    RemoveGuide { index: usize },
    SetResolution { ppi: f32 },
    ApplyFilter { layer: String, filter: Filter },
    AddAdjustment { filter: Filter },
    Undo {},
    Redo {},
    /// Every edit up to `end_group` becomes one undo step.
    BeginGroup {},
    EndGroup {},
}

fn full() -> f32 {
    1.0
}

const MAX_COORDINATE: i32 = 100_000;

pub struct Session {
    pub engine: RustEngine,
}

impl Session {
    pub fn new(engine: RustEngine) -> Self {
        Self { engine }
    }

    pub fn execute_json(&mut self, line: &str) -> Result<Value, String> {
        self.execute(serde_json::from_str(line).map_err(|e| e.to_string())?)
    }

    fn document(&self) -> Result<&ActiveProject, String> {
        self.engine.active.as_ref().ok_or_else(|| "No document is open".to_string())
    }

    fn index(&self, id: &str) -> Result<usize, String> {
        self.document()?.layers.iter().position(|l| l.id == id).ok_or_else(|| format!("No layer with id {id}"))
    }

    fn select(&mut self, id: &str) -> Result<(), String> {
        let idx = self.index(id)?;
        self.engine.set_active_layer(idx);
        Ok(())
    }

    fn outside_group(&self) -> Result<(), String> {
        if self.engine.active.as_ref().is_some_and(|a| a.in_task()) {
            return Err("Send end_group first".to_string());
        }
        Ok(())
    }

    pub fn execute(&mut self, command: Command) -> Result<Value, String> {
        let text = |e: crate::error::PhotoRustError| e.to_string();
        match command {
            Command::Create { name, width, height, background } => {
                self.outside_group()?;
                self.engine.run_project(CanvasSpec { name, width, height, background }).map_err(text)?;
                return self.state();
            }
            Command::Open { path, project_id } => {
                self.outside_group()?;
                match (path, project_id) {
                    (Some(path), None) => self.engine.open_image(&path).map_err(text)?,
                    (None, Some(id)) => {
                        self.engine.open_project(&id).map_err(text)?;
                    }
                    _ => return Err("Give either path or project_id".to_string()),
                }
                return self.state();
            }
            Command::Save { overwrite } => {
                let id = self.document()?.meta.id.clone();
                if !overwrite && self.engine.projects.project_exists(&id).map_err(text)? {
                    return Err("The project is already saved; set overwrite to replace it".to_string());
                }
                self.engine.save_project().map_err(text)?;
                return Ok(json!({ "project_id": id }));
            }
            Command::Distort { corners } => self.engine.distort_layer(&corners).map_err(text)?,
            Command::TransformSelection { corners } => self.engine.transform_selection(&corners).map_err(text)?,
            Command::Revert {} => self.engine.revert().map_err(text)?,
            Command::DuplicateDocument {} => {
                self.outside_group()?;
                self.engine.duplicate_document().map_err(text)?;
            }
            Command::ToggleLastState {} => {
                self.outside_group()?;
                if !self.engine.toggle_last_state() {
                    return Err("There is nothing to undo or redo".to_string());
                }
            }
            Command::SaveCopy { path, quality, overwrite } => {
                self.document()?;
                check_target(&path, &["png", "jpg", "jpeg", "webp", "tif", "tiff", "bmp", "gif", "psd"], overwrite)?;
                self.engine.save_copy(&path, quality.unwrap_or(90)).map_err(text)?;
                return Ok(json!({ "path": path }));
            }
            Command::Export { path, quality, progressive, overwrite } => {
                self.document()?;
                check_target(&path, &["png", "jpg", "jpeg", "webp", "tif", "tiff", "bmp", "gif", "psd"], overwrite)?;
                self.engine.export_with_options(&path, quality.unwrap_or(75), progressive).map_err(text)?;
                return Ok(json!({ "path": path }));
            }
            Command::State {} => return self.state(),
            Command::Preview { path, layer, max_dim, overwrite } => return self.preview(&path, layer.as_deref(), max_dim, overwrite),
            Command::QuickSelect { points, radius, tolerance, add, sample_all, enhance_edge } => {
                self.document()?;
                if !(0.5..=250.0).contains(&radius) {
                    return Err("radius must be from 0.5 to 250".to_string());
                }
                let a = self.engine.active.as_mut().ok_or("No document is open")?;
                let size = (a.meta.width as usize, a.meta.height as usize);
                let all = sample_all.then(|| crate::selection::flat(&a.layers, a.meta.width, a.meta.height));
                let found = all.as_ref().or_else(|| a.current_layer()).and_then(|l| crate::selection::quick(l, &points, radius, tolerance.unwrap_or(32), size));
                let found = match found {
                    Some(f) if enhance_edge => crate::selection::enhance_edge(f, size),
                    other => other,
                };
                let found = found.ok_or("Nothing is under those points")?;
                let how = if add { crate::selection::Combine::Add } else { crate::selection::Combine::New };
                a.selection = crate::selection::combine(a.selection.as_ref(), Some(found), how, size);
            }
            Command::ObjectSelect { x0, y0, x1, y1 } => {
                self.document()?;
                if x1 <= x0 || y1 <= y0 {
                    return Err("The box is empty".to_string());
                }
                let a = self.engine.active.as_mut().ok_or("No document is open")?;
                let size = (a.meta.width as usize, a.meta.height as usize);
                let found = a.current_layer().and_then(|l| crate::selection::object(l, [x0, y0, x1, y1], 40, size));
                a.selection = Some(found.ok_or("No subject stands out in that box")?);
            }
            Command::BrushAdjust { layer, mask } => {
                if !mask.is_valid() {
                    return Err("The brush mask needs a stroke and values in range".to_string());
                }
                self.select(&layer)?;
                self.engine.brush_adjust(&mask).map_err(text)?;
            }
            Command::Liquify { strokes } => {
                if strokes.iter().all(|s| s.points.is_empty()) {
                    return Err("Liquify needs a stroke".to_string());
                }
                if strokes.iter().any(|s| !(1.0..=2000.0).contains(&s.radius) || !(1.0..=100.0).contains(&s.pressure)) {
                    return Err("Radius is 1 to 2000 and pressure 1 to 100".to_string());
                }
                self.engine.liquify(&strokes).map_err(text)?;
            }
            Command::PuppetWarp { pins } => self.engine.puppet_warp(&pins).map_err(text)?,
            Command::ActionRecord {} => self.engine.start_action().map_err(text)?,
            Command::ActionStop { name } => self.engine.stop_action(&name).map_err(text)?,
            Command::ActionPlay { name } => self.engine.play_action(&name).map_err(text)?,
            Command::ExportPdf { path, overwrite } => {
                if !overwrite && path.exists() {
                    return Err(format!("{} already exists", path.display()));
                }
                self.engine.export_pdf(&path).map_err(text)?;
            }
            Command::PdfPresentation { from, path, overwrite } => {
                if !overwrite && path.exists() {
                    return Err(format!("{} already exists", path.display()));
                }
                self.engine.pdf_presentation(&from, &path).map_err(text)?;
            }
            Command::ProcessImages { from, to, format, max_side } => {
                self.engine.process_images(&from, &to, &format, max_side).map_err(text)?;
            }
            Command::AddSlice { x0, y0, x1, y1 } => self.engine.add_slice([x0, y0, x1, y1]).map_err(text)?,
            Command::ClearSlices {} => self.engine.clear_slices(),
            Command::ExportSlices { to } => {
                self.engine.export_slices(&to).map_err(text)?;
            }
            Command::DefinePattern {} => self.engine.define_pattern().map_err(text)?,
            Command::FillPattern {} => self.engine.fill_pattern().map_err(text)?,
            Command::Grayscale {} => self.engine.convert_to_grayscale().map_err(text)?,
            Command::AutoBlackWhite {} => self.engine.auto_black_and_white().map_err(text)?,
            Command::ColorLookup { path } => self.engine.color_lookup(&path).map_err(text)?,
            Command::PerspectiveCrop { corners } => self.engine.perspective_crop(corners).map_err(text)?,
            Command::SelectRect { x0, y0, x1, y1 } => {
                self.document()?;
                if x1 <= x0 || y1 <= y0 {
                    return Err("The box is empty".to_string());
                }
                self.engine.select_shape(x0, y0, x1, y1, false).map_err(text)?;
            }
            Command::Reselect {} => self.engine.reselect().map_err(text)?,
            Command::ModifySelection { how, by } => self.engine.modify_selection(how, by).map_err(text)?,
            Command::GrowSelection { similar } => self.engine.grow_selection(similar).map_err(text)?,
            Command::StrokeSelection { width, color } => self.engine.stroke_selection(width, color).map_err(text)?,
            Command::ContentAwareFill {} => self.engine.content_aware_fill().map_err(text)?,
            Command::LastFilter {} => self.engine.last_filter_again().map_err(text)?,
            Command::CropToSelection {} => self.engine.crop_to_selection().map_err(text)?,
            Command::Trim {} => self.engine.trim().map_err(text)?,
            Command::RevealAll {} => self.engine.reveal_all().map_err(text)?,
            Command::SelectAll {} => self.engine.select_all().map_err(text)?,
            Command::Deselect {} => self.engine.deselect().map_err(text)?,
            Command::InvertSelection {} => self.engine.invert_selection().map_err(text)?,
            Command::SetPath { anchors, closed } => {
                self.document()?;
                if !(2..=crate::path::MAX_ANCHORS).contains(&anchors.len()) {
                    return Err(format!("A path needs 2 to {} anchors", crate::path::MAX_ANCHORS));
                }
                let mut values = anchors.iter().flat_map(|a| [Some(a.point), a.handle_in, a.handle_out].into_iter().flatten().flatten());
                if values.any(|v| v.abs() > MAX_COORDINATE as f32) {
                    return Err("Coordinates must be within 100000".to_string());
                }
                if let Some(a) = self.engine.active.as_mut() {
                    a.path = Some(crate::path::VectorPath { anchors, closed });
                }
            }
            Command::ClearPath {} => {
                self.document()?;
                if let Some(a) = self.engine.active.as_mut() {
                    a.path = None;
                }
            }
            Command::TimelapseStart {} => return Ok(json!({ "frames": self.engine.timelapse_start().map_err(text)? })),
            Command::TimelapsePause {} => return Ok(json!({ "frames": self.engine.timelapse_pause().map_err(text)? })),
            Command::ExportTimelapse { path, speed, overwrite } => {
                if !overwrite && path.exists() {
                    return Err(format!("{} already exists", path.display()));
                }
                return Ok(json!({ "frames": self.engine.export_timelapse(&path, speed.unwrap_or(1.0)).map_err(text)? }));
            }
            Command::PathToSelection {} => self.engine.select_path().map_err(text)?,
            Command::SaveSelection { name } => {
                let name = self.engine.save_selection(name).map_err(text)?;
                return Ok(json!({ "name": name }));
            }
            Command::LoadSelection { name } => {
                if !self.engine.load_selection(&name) {
                    return Err(format!("There is no channel named {name}"));
                }
            }
            Command::DeleteChannel { name } => {
                if !self.engine.delete_channel(&name) {
                    return Err(format!("There is no channel named {name}"));
                }
            }
            Command::Gradient { from, to, stops, style, smoothness } => {
                self.document()?;
                if stops.len() < 2 {
                    return Err("A gradient needs two stops".to_string());
                }
                let gradient = crate::gradient::Gradient { stops, smoothness: smoothness.clamp(0.0, 1.0) };
                if !self.engine.paint_gradient(from.into(), to.into(), style, &gradient, 1.0, false) {
                    return Err("The two points are too close".to_string());
                }
            }
            Command::NoiseGradient { from, to, seed, roughness, any_color, transparency } => {
                self.document()?;
                let gradient = crate::gradient::Gradient::noise(seed, roughness, !any_color, transparency);
                if !self.engine.paint_gradient(from.into(), to.into(), Default::default(), &gradient, 1.0, false) {
                    return Err("The two points are too close".to_string());
                }
            }
            Command::AddText { text, x, y, size, color, boxed } => {
                self.document()?;
                if text.is_empty() {
                    return Err("The text is empty".to_string());
                }
                if !(1.0..=1296.0).contains(&size) {
                    return Err("The type size is 1 to 1296".to_string());
                }
                if boxed.is_some_and(|b| b.iter().any(|side| *side < 1.0)) {
                    return Err("The text box needs a width and a height".to_string());
                }
                let mut data = crate::text::TextData::new((x, y), 0);
                data.boxed = boxed;
                data.replace(0, 0, &text, &crate::text::CharStyle { size, color, ..Default::default() });
                self.engine.add_text(data).map_err(|e| e.to_string())?;
            }
            Command::PaintStroke { points, size, color, hardness, opacity, flow, smoothing, square, erase } => {
                self.document()?;
                if points.is_empty() {
                    return Err("A stroke needs at least one point".to_string());
                }
                if !(1.0..=500.0).contains(&size) {
                    return Err("The brush size is 1 to 500".to_string());
                }
                let brush = crate::brush::Brush { radius: size * 0.5, hardness, opacity, flow, smoothing, square, color, erase };
                let points: Vec<_> = points.into_iter().map(Into::into).collect();
                if !self.engine.paint_stroke(&points, brush) {
                    return Err("There is no layer to paint on".to_string());
                }
            }
            Command::CloneStroke { source, points, size, hardness, heal } => {
                self.document()?;
                if points.is_empty() {
                    return Err("A stroke needs at least one point".to_string());
                }
                if !(1.0..=500.0).contains(&size) {
                    return Err("The brush size is 1 to 500".to_string());
                }
                let points: Vec<_> = points.into_iter().map(Into::into).collect();
                if !self.engine.clone_stroke(source.into(), &points, size * 0.5, hardness.clamp(0.0, 1.0), heal) {
                    return Err("There is no layer to paint on".to_string());
                }
            }
            Command::DeleteAdjustmentPreset { name } => {
                if !self.engine.delete_adjustment_preset(&name).map_err(text)? {
                    return Err(format!("There is no preset named {name}"));
                }
            }
            Command::LevelsMask { black, gamma, white } => {
                if !self.engine.filter_mask(crate::filters::Filter::Levels(black, gamma, white)) {
                    return Err("The layer has no mask".to_string());
                }
            }
            Command::AddMask {} => self.engine.add_mask().map_err(text)?,
            Command::SelectAndMask { smooth, feather, contrast, shift, to_mask } => {
                let by = crate::refine::Refine { smooth, feather, contrast, shift };
                if !by.is_valid() {
                    return Err("Select and Mask has a value out of range".to_string());
                }
                self.engine.select_and_mask(by, to_mask).map_err(text)?;
            }
            Command::ColorRange { color, fuzziness, to_mask } => {
                if fuzziness > 200 {
                    return Err("Fuzziness goes from 0 to 200".to_string());
                }
                self.engine.select_color_range(color, fuzziness, to_mask).map_err(text)?;
            }
            Command::FilterMask { filter } => {
                check_filter(filter)?;
                if !self.engine.filter_mask(filter) {
                    return Err("The layer has no mask".to_string());
                }
            }
            Command::RotateLayer { degrees } => self.engine.rotate_layer_by(degrees).map_err(text)?,
            Command::SaveAdjustmentPreset { name } => {
                let Some(name) = self.engine.save_adjustment_preset(name).map_err(text)? else {
                    return Err("There is no adjustment layer to save".to_string());
                };
                return Ok(json!({ "name": name }));
            }
            Command::ApplyAdjustmentPreset { name } => {
                self.document()?;
                if !self.engine.apply_adjustment_preset(&name).map_err(text)? {
                    return Err(format!("There is no preset named {name}"));
                }
            }
            Command::Snapshot {} => {
                let name = self.engine.take_snapshot().map_err(text)?;
                return Ok(json!({ "name": name }));
            }
            Command::AddLayer { name, above } => {
                self.document()?;
                if let Some(id) = above {
                    self.select(&id)?;
                }
                let idx = self.engine.add_layer(name).map_err(text)?;
                return Ok(json!({ "id": self.document()?.layers[idx].id }));
            }
            Command::DeleteLayer { layer } => {
                self.select(&layer)?;
                self.engine.delete_active_layer().map_err(text)?;
            }
            Command::MoveLayer { layer, to } => {
                let from = self.index(&layer)?;
                self.engine.move_layer(from, to).map_err(text)?;
            }
            Command::SetLocked { layer, locked } => {
                let idx = self.index(&layer)?;
                if self.document()?.layers[idx].locked != locked {
                    self.engine.toggle_lock(idx);
                }
            }
            Command::SetOpacity { layer, opacity } => {
                if !(0.0..=1.0).contains(&opacity) {
                    return Err("opacity must be from 0 to 1".to_string());
                }
                let idx = self.index(&layer)?;
                self.engine.set_layer_opacity(idx, opacity).map_err(text)?;
            }
            Command::SetBlendMode { layer, mode } => {
                let idx = self.index(&layer)?;
                let mut style = self.document()?.layers[idx].style.clone();
                style.blend = mode;
                self.engine.set_layer_style(idx, style).map_err(text)?;
            }
            Command::RestoreSnapshot { name } => {
                if !self.engine.restore_snapshot(&name) {
                    return Err(format!("There is no snapshot named {name}"));
                }
            }
            Command::Fade { opacity, mode } => {
                if !(0.0..=1.0).contains(&opacity) {
                    return Err("opacity must be from 0 to 1".to_string());
                }
                self.engine.fade(opacity, mode).map_err(text)?;
            }
            Command::SetPassThrough { layer } => {
                let idx = self.index(&layer)?;
                if !self.document()?.layers[idx].group {
                    return Err("Only a group can be Pass Through".to_string());
                }
                self.engine.set_pass_through(idx).map_err(text)?;
            }
            Command::GroupLayer { layer } => {
                let idx = self.index(&layer)?;
                if let Some(a) = self.engine.active.as_mut() {
                    a.active_layer = idx;
                }
                self.engine.group_active_layer().map_err(text)?;
            }
            Command::Warp { points } => {
                let mesh: crate::warp::Mesh = points.try_into().map_err(|_| "Warp needs 16 points".to_string())?;
                let limit = crate::canvas::MAX_CANVAS_DIM;
                if mesh.iter().flatten().any(|v| v.abs() > limit as f32) {
                    return Err(format!("Warp points must be within {limit}"));
                }
                self.engine.warp_layer(&mesh).map_err(text)?;
            }
            Command::DrawShape { layer, shape, x0, y0, x1, y1, color, filled, stroke } => {
                let stroke = stroke.unwrap_or(1);
                if [x0, y0, x1, y1].iter().any(|v| v.unsigned_abs() > MAX_COORDINATE as u32) || !(1..=1000).contains(&stroke) {
                    return Err("Coordinates must be within 100000 and stroke from 1 to 1000".to_string());
                }
                self.select(&layer)?;
                self.engine.draw_shape(shape == Shape::Ellipse, (x0, y0), (x1, y1), color, filled, stroke).map_err(text)?;
            }
            Command::Fill { layer, color, opacity, mode, preserve_transparency } => {
                if !(0.0..=1.0).contains(&opacity) {
                    return Err("opacity must be from 0 to 1".to_string());
                }
                self.select(&layer)?;
                self.engine.fill_with(color, opacity, mode, preserve_transparency).map_err(text)?;
            }
            Command::AddGuide { vertical, position } => {
                self.engine.add_guide(vertical, position).map_err(text)?;
            }
            Command::SetResolution { ppi } => {
                self.engine.set_resolution(ppi).map_err(text)?;
            }
            Command::MoveGuide { index, position } => {
                self.engine.move_guide(index, Some(position)).map_err(text)?;
            }
            Command::RemoveGuide { index } => {
                self.engine.move_guide(index, None).map_err(text)?;
            }
            Command::ClearGuides {} => {
                self.document()?;
                self.engine.clear_guides();
            }
            Command::ApplyFilter { layer, filter } => {
                check_filter(filter)?;
                self.select(&layer)?;
                self.engine.apply_filter(filter).map_err(text)?;
            }
            Command::AddAdjustment { filter } => {
                check_filter(filter)?;
                self.document()?;
                self.engine.add_adjustment_layer(filter).map_err(text)?;
                let active = self.document()?;
                return Ok(json!({ "id": active.current_layer().map(|l| l.id.clone()) }));
            }
            Command::Undo {} => {
                self.outside_group()?;
                if !self.engine.undo() {
                    return Err("Nothing to undo".to_string());
                }
            }
            Command::Redo {} => {
                self.outside_group()?;
                if !self.engine.redo() {
                    return Err("Nothing to redo".to_string());
                }
            }
            Command::BeginGroup {} => {
                self.document()?;
                self.outside_group()?;
                self.engine.begin_task();
            }
            Command::EndGroup {} => {
                if !self.document()?.in_task() {
                    return Err("No group is open".to_string());
                }
                self.engine.end_task("Agent Task");
            }
        }
        Ok(Value::Null)
    }

    fn state(&self) -> Result<Value, String> {
        let a = self.document()?;
        let layers: Vec<Value> = a
            .layers
            .iter()
            .map(|l| {
                let kind = if l.group {
                    "group"
                } else if l.adjustment.is_some() {
                    "adjustment"
                } else if l.text.is_some() {
                    "type"
                } else {
                    "pixels"
                };
                json!({
                    "id": l.id, "name": l.name, "kind": kind, "visible": l.visible, "locked": l.locked,
                    "opacity": l.opacity, "pass_through": l.group && !l.isolated, "parent": l.parent, "x": l.x, "y": l.y, "width": l.width, "height": l.height,
                })
            })
            .collect();
        let selection = a.selection.as_ref().map(|s| {
            json!({ "x0": s.x0, "y0": s.y0, "x1": s.x1, "y1": s.y1, "ellipse": s.ellipse, "inverted": s.inverted })
        });
        let (done, _) = a.history_len();
        Ok(json!({
            "project_id": a.meta.id, "name": a.meta.name, "width": a.meta.width, "height": a.meta.height,
            "active_layer": a.current_layer().map(|l| l.id.clone()), "layers": layers, "selection": selection, "guides": a.guides, "resolution": a.meta.resolution,
            "history": a.history_names()[..done], "can_redo": a.can_redo(),
        }))
    }

    fn preview(&mut self, path: &Path, layer: Option<&str>, max_dim: Option<u32>, overwrite: bool) -> Result<Value, String> {
        let max_dim = max_dim.unwrap_or(1024);
        if !(1..=8192).contains(&max_dim) {
            return Err("max_dim must be from 1 to 8192".to_string());
        }
        check_target(path, &["png"], overwrite)?;
        let only = layer.map(|id| self.index(id)).transpose()?;
        let a = self.engine.active.as_mut().ok_or_else(|| "No document is open".to_string())?;
        let (w, h) = (a.meta.width, a.meta.height);
        let pixels = match only {
            Some(idx) => {
                let mut one = a.layers[idx].clone();
                (one.visible, one.clipped, one.parent) = (true, false, None);
                composite_layers(w, h, std::slice::from_ref(&one))
            }
            None => a.composite().to_vec(),
        };
        let mut img = RgbaImage::from_raw(w, h, pixels).ok_or("The canvas has no pixels")?;
        if w.max(h) > max_dim {
            let scale = |v: u32| ((u64::from(v) * u64::from(max_dim) / u64::from(w.max(h))) as u32).max(1);
            img = image::imageops::thumbnail(&img, scale(w), scale(h));
        }
        img.save_with_format(path, image::ImageFormat::Png).map_err(|e| e.to_string())?;
        Ok(json!({ "path": path, "width": img.width(), "height": img.height() }))
    }
}

fn check_target(path: &Path, formats: &[&str], overwrite: bool) -> Result<(), String> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    if !formats.contains(&ext.as_str()) {
        return Err(format!("The file name must end in one of: {}", formats.join(", ")));
    }
    if !overwrite && path.exists() {
        return Err(format!("{} exists; set overwrite to replace it", path.display()));
    }
    Ok(())
}

/// Refuses values outside the ranges the GUI sliders allow.
fn check_filter(mut filter: Filter) -> Result<(), String> {
    let mut good = filter.setting().is_none_or(|(_, v, low, high)| (low..=high).contains(&v));
    good &= filter.fields().iter().all(|(_, v, low, high)| (*low..=*high).contains(&**v));
    good &= match filter {
        Filter::Levels(black, gamma, white) => black < white && (10..=999).contains(&gamma),
        Filter::HueSaturation(h, s, l) => (-180..=180).contains(&h) && (-100..=100).contains(&s) && (-100..=100).contains(&l),
        Filter::MinimumShaped(tenths, _) => (2..=200).contains(&tenths),
        Filter::GradientFill(_, _, _, angle, scale, _) => (-180..=180).contains(&angle) && (10..=150).contains(&scale),
        Filter::PhotoFilterColor(_, density, _) => density <= 100,
        Filter::GradientRamp(ramp) => ramp.is_valid(),
        Filter::CameraRawGlow([amount, range, spread, warmth, direction, motion]) => {
            [amount, range, spread].iter().all(|v| (0..=100).contains(v)) && (-100..=100).contains(&warmth) && (-180..=180).contains(&direction) && (0..=1).contains(&motion)
        }
        Filter::CameraRawMask([shape, x0, y0, x1, y1, ..]) => {
            // A linear mask needs two points; an ellipse needs width and height.
            if shape == 0 { (x0, y0) != (x1, y1) } else { x0 != x1 && y0 != y1 }
        }
        Filter::CameraRawRange([low, high, ..]) => low <= high,
        Filter::CameraRawMix(curve, mixer) => curve.iter().chain(mixer.iter().flatten()).all(|v| (-100..=100).contains(v)),
        _ => true,
    };
    if good { Ok(()) } else { Err(format!("{} has a value out of range", filter.label())) }
}
