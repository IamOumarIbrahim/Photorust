//! Actions: edits recorded by name and played back on the active layer.
use crate::engine::RustEngine;
use crate::error::{PhotoRustError, Result};
use crate::filters::{Filter, Turn};
use crate::style::BlendMode;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub enum Step {
    Filter(Filter),
    BrushAdjust(crate::brush_mask::BrushMask),
    Adjustment(Filter),
    ImageSize(u32, u32),
    CanvasSize(u32, u32, (u8, u8), [u8; 4]),
    Crop(i32, i32, i32, i32),
    RotateCanvas(Turn),
    FlipHorizontal,
    FlipVertical,
    Fill([u8; 3], f32, BlendMode, bool),
    FillLayer([u8; 4]),
    FillPattern,
    AddLayer(Option<String>),
    DuplicateLayer,
    MergeDown,
    MergeVisible,
    Flatten,
    Grayscale,
    /// A box or ellipse selection: left, top, right, bottom, ellipse.
    Select(i32, i32, i32, i32, bool),
    SelectAll,
    Deselect,
    InvertSelection,
    SelectAndMask(crate::refine::Refine, bool),
    ColorRange([u8; 3], u32, bool),
}

impl Step {
    pub fn label(&self) -> String {
        match self {
            Step::Filter(f) => f.label().to_string(),
            Step::BrushAdjust(_) => "Camera Raw Brush".to_string(),
            Step::Adjustment(f) => format!("New {} layer", f.label()),
            Step::ImageSize(w, h) => format!("Image Size {w} x {h}"),
            Step::CanvasSize(w, h, ..) => format!("Canvas Size {w} x {h}"),
            Step::Crop(..) => "Crop".to_string(),
            Step::RotateCanvas(_) => "Rotate Canvas".to_string(),
            Step::FlipHorizontal => "Flip Horizontal".to_string(),
            Step::FlipVertical => "Flip Vertical".to_string(),
            Step::Fill(..) | Step::FillLayer(_) => "Fill".to_string(),
            Step::FillPattern => "Pattern Fill".to_string(),
            Step::AddLayer(_) => "New Layer".to_string(),
            Step::DuplicateLayer => "Duplicate Layer".to_string(),
            Step::MergeDown => "Merge Down".to_string(),
            Step::MergeVisible => "Merge Visible".to_string(),
            Step::Flatten => "Flatten".to_string(),
            Step::Grayscale => "Convert to Grayscale".to_string(),
            Step::Select(.., true) => "Select Ellipse".to_string(),
            Step::Select(..) => "Select Rectangle".to_string(),
            Step::SelectAll => "Select All".to_string(),
            Step::Deselect => "Deselect".to_string(),
            Step::InvertSelection => "Inverse".to_string(),
            Step::SelectAndMask(..) => "Select and Mask".to_string(),
            Step::ColorRange(..) => "Color Range".to_string(),
        }
    }
}

/// Saved to actions.json beside the settings.
#[derive(Default)]
pub struct Actions {
    pub saved: Vec<(String, Vec<Step>)>,
    /// The steps so far, while recording.
    pub recording: Option<Vec<Step>>,
    /// Above zero inside an edit, so the edits it makes are not recorded too.
    depth: u32,
}

impl RustEngine {
    fn recorded<T>(&mut self, step: Step, edit: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        self.actions.depth += 1;
        let done = edit(self);
        self.actions.depth -= 1;
        if done.is_ok()
            && self.actions.depth == 0
            && let Some(steps) = &mut self.actions.recording
        {
            steps.push(step);
        }
        done
    }

    pub fn start_action(&mut self) -> Result<()> {
        if self.actions.recording.is_some() {
            return Err(PhotoRustError::Io(std::io::Error::other("An action is already being recorded")));
        }
        self.actions.recording = Some(Vec::new());
        Ok(())
    }

    /// Ends the recording and keeps it under `name`, replacing one of that name.
    pub fn stop_action(&mut self, name: &str) -> Result<()> {
        let steps = self.actions.recording.take().unwrap_or_default();
        if steps.is_empty() {
            return Err(PhotoRustError::Io(std::io::Error::other("Nothing was recorded")));
        }
        self.actions.saved.retain(|(n, _)| n != name);
        self.actions.saved.push((name.to_string(), steps));
        self.save_actions()
    }

    fn actions_file(&self) -> std::path::PathBuf {
        self.config_store.path().with_file_name("actions.json")
    }

    /// A missing or unreadable file means no saved actions.
    pub(crate) fn load_actions(&mut self) {
        if let Ok(text) = std::fs::read_to_string(self.actions_file())
            && let Ok(saved) = serde_json::from_str(&text)
        {
            self.actions.saved = saved;
        }
    }

    pub fn save_actions(&self) -> Result<()> {
        let text = serde_json::to_string_pretty(&self.actions.saved).map_err(std::io::Error::other)?;
        std::fs::write(self.actions_file(), text)?;
        Ok(())
    }

    /// Stops at the first step that fails; the ones before it stay and can be undone.
    pub fn play_action(&mut self, name: &str) -> Result<()> {
        let steps = self.actions.saved.iter().find(|(n, _)| n == name).map(|(_, s)| s.clone());
        let steps = steps.ok_or_else(|| PhotoRustError::Io(std::io::Error::other(format!("There is no action named {name}"))))?;
        for step in steps {
            match step {
                Step::Filter(f) => self.apply_filter(f),
                Step::BrushAdjust(mask) => self.brush_adjust(&mask),
                Step::Adjustment(f) => self.add_adjustment_layer(f),
                Step::ImageSize(w, h) => self.resize_image(w, h),
                Step::CanvasSize(w, h, anchor, fill) => self.resize_canvas(w, h, anchor, fill),
                Step::Crop(x0, y0, x1, y1) => self.crop(x0, y0, x1, y1),
                Step::RotateCanvas(turn) => self.rotate_canvas(turn),
                Step::FlipHorizontal => self.flip_active_layer_horizontal(),
                Step::FlipVertical => self.flip_active_layer_vertical(),
                Step::Fill(c, o, m, p) => self.fill_with(c, o, m, p),
                Step::FillLayer(c) => self.fill_active_layer(c),
                Step::FillPattern => self.fill_pattern(),
                Step::AddLayer(n) => self.add_layer(n).map(|_| ()),
                Step::DuplicateLayer => self.duplicate_active_layer().map(|_| ()),
                Step::MergeDown => self.merge_down(),
                Step::MergeVisible => self.merge_visible(),
                Step::Flatten => self.flatten(),
                Step::Grayscale => self.convert_to_grayscale(),
                Step::Select(x0, y0, x1, y1, ellipse) => self.select_shape(x0, y0, x1, y1, ellipse),
                Step::SelectAll => self.select_all(),
                Step::Deselect => self.deselect(),
                Step::InvertSelection => self.invert_selection(),
                Step::SelectAndMask(by, to_mask) => self.select_and_mask(by, to_mask),
                Step::ColorRange(color, fuzziness, to_mask) => self.select_color_range(color, fuzziness, to_mask),
            }?;
        }
        Ok(())
    }
}

// Each of these does the edit and notes it for the action being recorded.
impl RustEngine {
    pub fn apply_filter(&mut self, filter: Filter) -> Result<()> {
        self.recorded(Step::Filter(filter), |e| e.apply_filter_now(filter))
    }

    pub fn brush_adjust(&mut self, mask: &crate::brush_mask::BrushMask) -> Result<()> {
        self.recorded(Step::BrushAdjust(mask.clone()), |e| e.brush_adjust_now(mask))
    }

    pub fn add_adjustment_layer(&mut self, filter: Filter) -> Result<()> {
        self.recorded(Step::Adjustment(filter), |e| e.add_adjustment_layer_now(filter))
    }

    pub fn resize_image(&mut self, width: u32, height: u32) -> Result<()> {
        self.recorded(Step::ImageSize(width, height), |e| e.resize_image_now(width, height))
    }

    pub fn resize_canvas(&mut self, width: u32, height: u32, anchor: (u8, u8), fill: [u8; 4]) -> Result<()> {
        self.recorded(Step::CanvasSize(width, height, anchor, fill), |e| e.resize_canvas_now(width, height, anchor, fill))
    }

    pub fn crop(&mut self, x0: i32, y0: i32, x1: i32, y1: i32) -> Result<()> {
        self.recorded(Step::Crop(x0, y0, x1, y1), |e| e.crop_now(x0, y0, x1, y1))
    }

    pub fn rotate_canvas(&mut self, turn: Turn) -> Result<()> {
        self.recorded(Step::RotateCanvas(turn), |e| e.rotate_canvas_now(turn))
    }

    pub fn flip_active_layer_horizontal(&mut self) -> Result<()> {
        self.recorded(Step::FlipHorizontal, |e| e.flip_active_layer_horizontal_now())
    }

    pub fn flip_active_layer_vertical(&mut self) -> Result<()> {
        self.recorded(Step::FlipVertical, |e| e.flip_active_layer_vertical_now())
    }

    pub fn fill_with(&mut self, color: [u8; 3], opacity: f32, mode: BlendMode, preserve: bool) -> Result<()> {
        self.recorded(Step::Fill(color, opacity, mode, preserve), |e| e.fill_with_now(color, opacity, mode, preserve))
    }

    pub fn fill_active_layer(&mut self, color: [u8; 4]) -> Result<()> {
        self.recorded(Step::FillLayer(color), |e| e.fill_active_layer_now(color))
    }

    pub fn fill_pattern(&mut self) -> Result<()> {
        self.recorded(Step::FillPattern, |e| e.fill_pattern_now())
    }

    pub fn add_layer(&mut self, name: Option<String>) -> Result<usize> {
        self.recorded(Step::AddLayer(name.clone()), |e| e.add_layer_now(name))
    }

    pub fn duplicate_active_layer(&mut self) -> Result<usize> {
        self.recorded(Step::DuplicateLayer, |e| e.duplicate_active_layer_now())
    }

    pub fn merge_down(&mut self) -> Result<()> {
        self.recorded(Step::MergeDown, |e| e.merge_down_now())
    }

    pub fn merge_visible(&mut self) -> Result<()> {
        self.recorded(Step::MergeVisible, |e| e.merge_visible_now())
    }

    pub fn flatten(&mut self) -> Result<()> {
        self.recorded(Step::Flatten, |e| e.flatten_now())
    }

    pub fn select_shape(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, ellipse: bool) -> Result<()> {
        self.recorded(Step::Select(x0, y0, x1, y1, ellipse), |e| e.set_selection_to(Some(crate::canvas::Selection::shape(x0, y0, x1, y1, ellipse))))
    }

    pub fn select_all(&mut self) -> Result<()> {
        self.recorded(Step::SelectAll, |e| {
            let meta = e.check_project().ok_or(PhotoRustError::NoActiveProject)?;
            e.set_selection_to(Some(crate::canvas::Selection::shape(0, 0, meta.width as i32, meta.height as i32, false)))
        })
    }

    pub fn deselect(&mut self) -> Result<()> {
        self.recorded(Step::Deselect, |e| {
            if let Some(a) = e.active.as_mut() {
                a.deselected = a.selection.clone().or(a.deselected.take());
            }
            e.set_selection_to(None)
        })
    }

    pub fn invert_selection(&mut self) -> Result<()> {
        self.recorded(Step::InvertSelection, |e| {
            let selection = e.active.as_mut().and_then(|a| a.selection.as_mut()).ok_or(PhotoRustError::NoSelection)?;
            selection.inverted = !selection.inverted;
            Ok(())
        })
    }

    fn set_selection_to(&mut self, selection: Option<crate::canvas::Selection>) -> Result<()> {
        self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?.selection = selection;
        Ok(())
    }

    /// Notes a box or ellipse dragged out on the canvas.
    pub fn note_selection(&mut self, s: &crate::canvas::Selection) {
        let _ = self.recorded(Step::Select(s.x0, s.y0, s.x1, s.y1, s.ellipse), |_| Ok(()));
    }

    pub fn select_and_mask(&mut self, by: crate::refine::Refine, to_mask: bool) -> Result<()> {
        self.recorded(Step::SelectAndMask(by, to_mask), |e| e.select_and_mask_now(by, to_mask))
    }

    pub fn select_color_range(&mut self, color: [u8; 3], fuzziness: u32, to_mask: bool) -> Result<()> {
        self.recorded(Step::ColorRange(color, fuzziness, to_mask), |e| e.select_color_range_now(color, fuzziness, to_mask))
    }

    pub fn convert_to_grayscale(&mut self) -> Result<()> {
        self.recorded(Step::Grayscale, |e| e.convert_to_grayscale_now())
    }

}
