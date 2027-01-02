use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc::{self, Receiver};
use std::thread;

use chrono::Local;
use eframe::egui::{
    self, Color32, ColorImage, CursorIcon, Pos2, Rect, RichText, Sense, Stroke, TextureHandle,
    TextureOptions, Vec2, ViewportCommand,
};

use crate::canvas::{Adjustments, CanvasSpec, DirtyRect, Layer, ToolKind, guide_lines, snap_delta};
use crate::config::LayoutConfig;
use crate::engine::RustEngine;
use crate::projects::ProjectMeta;

#[path = "layers_panel.rs"]
mod layers_panel;
#[path = "search.rs"]
pub(crate) mod search;
#[path = "adjust_controls.rs"]
pub(crate) mod adjust_controls;
#[path = "guides.rs"]
mod guides;
use guides::guide_snap;
#[path = "edit_ops_ui.rs"]
mod edit_ops_ui;
#[path = "fill_dialog.rs"]
mod fill_dialog;
#[path = "fade_dialog.rs"]
mod fade_dialog;
#[path = "filter_menu.rs"]
mod filter_menu;
#[path = "color_picker.rs"]
mod color_picker;
#[path = "retouch_tools.rs"]
mod retouch_tools;
#[path = "preferences.rs"]
mod preferences;
#[path = "type_tool.rs"]
mod type_tool;
#[path = "text_panels.rs"]
mod text_panels;
#[path = "new_doc.rs"]
mod new_doc;
#[path = "workspace.rs"]
mod workspace;
#[path = "home.rs"]
mod home;
#[path = "select_crop.rs"]
mod select_crop;
#[path = "style_dialog.rs"]
mod style_dialog;
#[path = "shortcuts.rs"]
mod shortcuts;
#[path = "image_size.rs"]
mod image_size;
#[path = "mask_ui.rs"]
mod mask_ui;
#[path = "refine_ui.rs"]
mod refine_ui;
#[path = "tone_tools.rs"]
mod tone_tools;
use crate::gradient::GradientStyle;
#[path = "export_as.rs"]
mod export_as;

#[path = "view_turn.rs"]
mod view_turn;
#[path = "compare.rs"]
mod compare;
#[path = "warp_ui.rs"]
mod warp_ui;
#[path = "pen_ui.rs"]
mod pen_ui;
#[path = "timelapse_ui.rs"]
mod timelapse_ui;
#[path = "extras_ui.rs"]
mod extras_ui;
#[path = "liquify_ui.rs"]
mod liquify_ui;
#[path = "camera_raw_ui.rs"]
mod camera_raw_ui;
#[path = "keymap.rs"]
mod keymap;
#[path = "actions_ui.rs"]
mod actions_ui;
#[path = "publish_ui.rs"]
mod publish_ui;
use view_turn::Turned;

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
    let resp = resp.on_hover_text(tip);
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

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum View {
    #[default]
    Picture,
    /// 0 red, 1 green, 2 blue.
    Channel(usize),
    Mask,
    /// A saved alpha channel, by its place in the list.
    Alpha(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Screen {
    Projects,
    CanvasPicker,
    Editor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FileDialogKind {
    Import,
    Export,
    /// An image file opened as a new project.
    Open,
    SaveAs,
    Timelapse,
    Lut,
    Pdf,
    Presentation,
    Slices,
    ProcessFrom,
    ProcessTo,
    SaveCopy,
    /// Import as a layer, then Free Transform.
    Place,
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
    Open,
    Exit,
    /// Close All: ask about each open document in turn.
    All,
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

#[derive(Debug, Clone, Copy)]
enum TransformCommand {
    /// Degrees clockwise.
    Turn(f32),
    FlipHorizontal,
    FlipVertical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TransformHandle {
    Move,
    Rotate,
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
    /// Radians clockwise about the middle of `dst_rect`.
    angle: f32,
    drag_start_angle: f32,
    flipped: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum ScreenMode {
    Standard,
    FullWithMenu,
    Full,
}

impl ScreenMode {
    const ALL: [(Self, &str); 3] = [
        (Self::Standard, "Standard Screen Mode"),
        (Self::FullWithMenu, "Full Screen Mode With Menu Bar"),
        (Self::Full, "Full Screen Mode\tF"),
    ];

    fn next(self) -> Self {
        match self {
            Self::Standard => Self::FullWithMenu,
            Self::FullWithMenu => Self::Full,
            Self::Full => Self::Standard,
        }
    }
}

pub struct PhotoRustApp {
    engine: RustEngine,
    screen: Screen,
    layout: LayoutConfig,
    projects_cache: Vec<ProjectMeta>,
    home: home::HomeState,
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
    new_doc: new_doc::NewDoc,
    retouch: retouch_tools::Retouch,
    text_session: Option<type_tool::Session>,
    /// Settings for the next new type layer.
    type_style: crate::text::CharStyle,
    type_align: u8,
    type_undo_taken: bool,
    /// Where each Layers row was drawn.
    layer_rows: Vec<(usize, Rect)>,
    /// What the canvas shows: the picture, one channel or the active mask.
    view: View,
    /// The next canvas click sets the white balance.
    picking_white_balance: bool,
    preferences: Option<crate::config::EngineConfig>,
    workspace_name: String,
    color_picker: Option<color_picker::ColorPicker>,
    filter_dialog: Option<filter_menu::FilterDialog>,
    fade_dialog: Option<fade_dialog::FadeDialog>,
    fill_dialog: Option<fill_dialog::FillDialog>,
    amount_dialog: Option<edit_ops_ui::AmountDialog>,
    search: Option<search::Search>,
    pattern_preview: bool,
    /// View > Flip Horizontal: mirrors the screen, not the picture.
    view_flip: bool,
    compare: Option<compare::Compare>,
    warp: Option<warp_ui::Warping>,
    pen_drag: Option<pen_ui::PenDrag>,
    show_timelapse: bool,
    show_actions: bool,
    keymap: keymap::Keymap,
    /// Colors the user added, beside the fixed palette.
    swatches: Vec<[u8; 3]>,
    /// Name typed for the action being recorded.
    action_name: String,
    timelapse_speed: f32,
    /// Window > Arrange: open documents side by side.
    tiled: bool,
    /// Font list search text and class.
    font_search: (String, usize),
    layer_angle: f32,
    /// Where the on-canvas colour picker is open.
    hud_picker: Option<Pos2>,
    tiled_rows: bool,
    /// Tiles in rows and columns, as near square as the count allows.
    tiled_grid: bool,
    /// One tile on the left, the others stacked on the right.
    tiled_stacked: bool,
    tile_textures: std::collections::HashMap<String, TextureHandle>,
    channel_thumbs: ((String, usize, usize), Vec<TextureHandle>),

    // Editor state (Photoshop FG/BG defaults: Black / White)
    tool: ToolKind,
    last_shape_tool: ToolKind,
    fg_color: [u8; 4],
    bg_color: [u8; 4],
    editing_bg_swatch: bool,
    brush_size: f32,
    brush_opacity: f32,
    brush_hardness: f32,
    /// Alt+drag in progress: start point, size and hardness.
    brush_resize: Option<(Pos2, f32, f32)>,
    last_marquee_tool: ToolKind,
    marquee_menu_open: bool,
    /// Where a marquee drag started, in canvas pixels.
    marquee_start: Option<Pos2>,
    selecting: select_crop::Selecting,
    /// The selection being moved and whether its pixels are copied (Alt).
    moving_selection: Option<(crate::canvas::Selection, bool)>,
    crop: select_crop::CropState,
    fill_tolerance: u8,
    shape_filled: bool,
    show_transform_controls: bool,
    adjustments: Adjustments,
    blur_radius: u32,
    zoom: f32,
    pan: Vec2,
    canvas_texture: Option<TextureHandle>,
    force_full_upload: bool,
    brush_stroke: Option<crate::brush::Stroke>,
    brush_flow: f32,
    brush_smoothing: f32,
    brush_square: bool,
    /// A painting tool drag is in progress (masks and tone tools).
    is_painting: bool,
    last_paint_pos: Option<Pos2>,
    shape_start: Option<Pos2>,
    shape_current: Option<Pos2>,
    move_dragging: Option<(usize, Layer, Pos2, (f32, f32, f32, f32))>,
    transform: Option<TransformState>,
    editing_layer_name: Option<(usize, String)>,

    // Right panel collapsible states (matching Photoshop's 3-panel dock)

    // Hover flyout menus for grouped tool icons
    shapes_menu_open: bool,

    // Async native file explorer dialog
    file_dialog_rx: Option<Receiver<FileDialogResult>>,
    /// A Content-Aware Fill running on its own thread.
    fill_rx: Option<Receiver<crate::error::Result<crate::edit_ops::FillJob>>>,

    canvas_rect: Rect,

    /// Size of the canvas area in the last frame, for Fit on Screen.
    viewport_size: Vec2,
    /// Tab hides the tools and panels without changing the saved workspace.
    panels_hidden: bool,
    /// View > Screen Mode. Not saved with the workspace.
    screen_mode: ScreenMode,
    show_guides: bool,
    lock_guides: bool,
    guide_drag: Option<guides::GuideDrag>,
    /// Top left of the rulers in the last frame.
    #[cfg(test)]
    ruler_origin: Pos2,
    guide_dialog: Option<guides::GuideDialog>,
    tab_used: bool,
    size_dialog: Option<image_size::SizeDialog>,
    export_dialog: Option<export_as::ExportDialog>,
    refine: Option<refine_ui::RefineDialog>,
    export_quality: u8,
    export_progressive: bool,
    /// Corners marked with the Perspective Crop tool, in canvas pixels.
    perspective: Vec<(f32, f32)>,
    processor: Option<publish_ui::Processor>,
    liquify: Option<liquify_ui::Workspace>,
    camera_raw: Option<camera_raw_ui::Workspace>,
    export_extension: Option<String>,
    /// Id of the layer whose mask is being painted instead of its pixels.
    mask_edit: Option<String>,
    tone: tone_tools::ToneState,
    last_fill_tool: ToolKind,
    last_tone_tool: ToolKind,
    /// Zoom and pan of each document that is not showing.
    views: std::collections::HashMap<String, (f32, Vec2, f32)>,
    /// Rotate View angle in radians, clockwise.
    view_angle: f32,
    /// View angle and pointer direction when a turning drag began.
    view_turning: Option<(f32, f32)>,
    /// Screen point the view turns about.
    view_pivot: Pos2,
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
    copied_at: Option<(i32, i32, u32, u32)>,
    /// Kept alive so that copied images stay available to other programs.
    clipboard: Option<arboard::Clipboard>,

    dock: egui_dock::DockState<workspace::Panel>,
    /// Layers whose effect list is folded away.
    folded_effects: std::collections::HashSet<String>,
    copied_style: Option<crate::style::LayerStyle>,
    /// The open Layer Style dialog.
    style_editor: Option<style_dialog::StyleEditor>,

    // Dialog / shutdown state
    dialog: Dialog,
    allow_close: bool,
}

/// The colors of the Swatches panel and the color picker.
pub(super) const PALETTE: &[[u8; 4]] = &[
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

impl PhotoRustApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let engine = RustEngine::with_defaults();
        let mut layout = engine.config_store.read_layout_config().unwrap_or_default();
        let projects_cache = engine.projects.read_projects_list().unwrap_or_default();
        // Workspaces saved before the panel groups existed start again from the new default.
        if layout.dock_version < 1 {
            layout.workspace = String::new();
            layout.dock_version = 1;
        }
        let dock = workspace::load_dock(&layout.workspace);

        // Disable egui's built-in Ctrl+Plus / Ctrl+Minus GUI scaling so Ctrl+/- zooms ONLY the canvas!
        cc.egui_ctx.options_mut(|o| {
            o.zoom_with_keyboard = false;
        });
        load_ui_font(&cc.egui_ctx);
        apply_photoshop_theme(&cc.egui_ctx, layout.dark_mode);

        let default_size = engine.config.default_brush_size.max(1.0);
        let default_width = engine.config.default_width;
        let default_height = engine.config.default_height;
        let default_bg = engine.config.default_background;
        let default_zoom = layout.default_zoom.clamp(0.1, 16.0);

        let mut app = Self {
            engine,
            screen: Screen::Projects,
            layout,
            projects_cache,
            home: Default::default(),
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
            new_doc: Default::default(),
            retouch: Default::default(),
            text_session: None,
            type_style: Default::default(),
            type_align: 0,
            type_undo_taken: false,
            layer_rows: Vec::new(),
            view: View::default(),
            picking_white_balance: false,
            preferences: None,
            workspace_name: String::new(),
            color_picker: None,
            filter_dialog: None,
            fade_dialog: None,
            fill_dialog: None,
            amount_dialog: None,
            search: None,
            pattern_preview: false,
            view_flip: false,
            compare: None,
            warp: None,
            pen_drag: None,
            show_timelapse: false,
            show_actions: false,
            keymap: Default::default(),
            swatches: Vec::new(),
            action_name: String::new(),
            timelapse_speed: 1.0,
            tiled: false,
            font_search: Default::default(),
            layer_angle: 0.0,
            hud_picker: None,
            tiled_rows: false,
            tiled_grid: false,
            tiled_stacked: false,
            tile_textures: Default::default(),
            channel_thumbs: Default::default(),
            tool: ToolKind::Brush,
            last_shape_tool: ToolKind::Rect,
            fg_color: [0, 0, 0, 255],
            bg_color: [255, 255, 255, 255],
            editing_bg_swatch: false,
            brush_size: default_size,
            brush_opacity: 1.0,
            brush_hardness: 0.7,
            brush_resize: None,
            last_marquee_tool: ToolKind::MarqueeRect,
            marquee_menu_open: false,
            marquee_start: None,
            selecting: select_crop::Selecting::new(),
            moving_selection: None,
            crop: Default::default(),
            fill_tolerance: 18,
            shape_filled: false,
            show_transform_controls: false,
            adjustments: Adjustments::default(),
            blur_radius: 0,
            zoom: default_zoom,
            pan: Vec2::ZERO,
            canvas_texture: None,
            force_full_upload: true,
            brush_stroke: None,
            brush_flow: 1.0,
            brush_smoothing: 0.0,
            brush_square: false,
            is_painting: false,
            last_paint_pos: None,
            shape_start: None,
            shape_current: None,
            move_dragging: None,
            transform: None,
            editing_layer_name: None,
            shapes_menu_open: false,
            file_dialog_rx: None,
            fill_rx: None,
            canvas_rect: Rect::NOTHING,

            viewport_size: Vec2::ZERO,
            panels_hidden: false,
            screen_mode: ScreenMode::Standard,
            show_guides: true,
            lock_guides: false,
            guide_drag: None,
            #[cfg(test)]
            ruler_origin: Pos2::ZERO,
            guide_dialog: None,
            tab_used: false,
            size_dialog: None,
            export_dialog: None,
            refine: None,
            export_quality: 90,
            export_progressive: false,
            perspective: Vec::new(),
            processor: None,
            liquify: None,
            camera_raw: None,
            export_extension: None,
            mask_edit: None,
            tone: Default::default(),
            last_fill_tool: ToolKind::Gradient,
            last_tone_tool: ToolKind::Dodge,
            views: Default::default(),
            view_angle: 0.0,
            view_turning: None,
            view_pivot: Pos2::ZERO,
            #[cfg(test)]
            row_rects: Vec::new(),
            space_panning: false,
            auto_select: false,
            thumbs: Default::default(),
            thumbs_stale: true,
            drag_layer: None,
            v_down: false,
            copied_at: None,
            clipboard: None,
            dialog: Dialog::None,
            style_editor: None,
            dock,
            folded_effects: Default::default(),
            copied_style: None,
            allow_close: false,
        };
        app.load_keymap();
        app.load_swatches();
        app
    }

    fn set_status(&mut self, msg: impl Into<String>, is_error: bool) {
        self.status_message = msg.into();
        self.status_is_error = is_error;
    }

    fn remember_tool(&mut self, tool: ToolKind) {
        match tool {
            ToolKind::Fill | ToolKind::Gradient => self.last_fill_tool = tool,
            ToolKind::Dodge | ToolKind::Burn | ToolKind::Sponge => self.last_tone_tool = tool,
            _ => {}
        }
    }

    fn select_tool(&mut self, tool: ToolKind) {
        self.remember_tool(tool);
        self.tool = tool;
        match tool {
            ToolKind::Rect | ToolKind::Ellipse => self.last_shape_tool = tool,
            t if t.is_marquee() => self.last_marquee_tool = tool,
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

    /// Free Transform or Warp is open: everything else waits.
    fn editing_shape(&self) -> bool {
        self.transform.is_some() || self.warp.is_some()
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
            angle: 0.0,
            drag_start_angle: 0.0,
            flipped: false,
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
        if tr.dst_rect != tr.src_rect || tr.angle != 0.0 || tr.flipped {
            self.engine.push_undo_snapshot("Free Transform");
        }
        if let Some(active) = self.engine.active.as_mut()
            && let Some(layer) = active.layers.get_mut(tr.layer_idx)
        {
            if tr.dst_rect != tr.src_rect || tr.angle != 0.0 || tr.flipped {
                let (cw, ch) = (active.meta.width, active.meta.height);
                layer.transform_rotated(&tr.src, tr.src_rect, tr.dst_rect, tr.angle, cw, ch);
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
        self.leave_document();
        self.screen = Screen::CanvasPicker;
    }

    fn clipboard(&mut self) -> Result<&mut arboard::Clipboard, arboard::Error> {
        if self.clipboard.is_none() {
            self.clipboard = Some(arboard::Clipboard::new()?);
        }
        self.clipboard.as_mut().ok_or(arboard::Error::ClipboardNotSupported)
    }

    /// The pixels Copy takes, trimmed, with their canvas position and size. Merged
    /// takes what is visible instead of the active layer.
    pub(crate) fn copied_pixels(&mut self, merged: bool) -> Option<(i32, i32, u32, u32, Vec<u8>)> {
        let active = self.engine.active.as_mut()?;
        let mut source = if merged {
            let (w, h) = (active.meta.width, active.meta.height);
            let mut flat = crate::canvas::Layer::new_transparent(String::new(), String::new(), w, h);
            flat.pixels = active.composite().to_vec();
            flat
        } else {
            active.current_layer()?.clone()
        };
        if let Some(sel) = active.selection.clone() {
            let blank = crate::canvas::Layer::new_transparent(String::new(), String::new(), 1, 1);
            sel.keep_outside(&mut source, &blank, (i32::MIN, i32::MIN, i32::MAX, i32::MAX));
        }
        if source.pixels.chunks_exact(4).all(|p| p[3] == 0) {
            return None;
        }
        let (x0, y0, x1, y1) = source.content_bounds();
        source.reframe(x0 as i32, y0 as i32, x1 as i32, y1 as i32);
        Some((x0 as i32, y0 as i32, source.width, source.height, source.pixels))
    }

    /// Returns true when the pixels reached the clipboard.
    fn copy_layer(&mut self, merged: bool) -> bool {
        let Some((x, y, w, h, bytes)) = self.copied_pixels(merged) else {
            self.set_status("Nothing to copy", true);
            return false;
        };
        self.copied_at = Some((x, y, w, h));
        let image = arboard::ImageData { width: w as usize, height: h as usize, bytes: bytes.into() };
        match self.clipboard().and_then(|c| c.set_image(image)) {
            Ok(()) => {
                self.set_status("Copied", false);
                true
            }
            Err(e) => {
                self.set_status(format!("Copy failed: {e}"), true);
                false
            }
        }
    }

    fn cut_layer(&mut self) {
        // Nothing is removed unless the copy is safe on the clipboard.
        if self.copy_layer(false) {
            let cleared = self.engine.clear_active_layer();
            self.report(cleared);
        }
    }

    /// Pastes a clipboard image, or an image file copied in the file manager, onto a new layer.
    fn paste_clipboard(&mut self, in_place: bool) {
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
        // Only what was copied here knows where it came from.
        let at = self.copied_at.filter(|c| in_place && (c.2, c.3) == (w, h)).map(|c| (c.0, c.1));
        match self.engine.paste_as_layer_at(w, h, &rgba, at) {
            Ok(()) => {
                self.force_full_upload = true;
                self.set_status(format!("Pasted {w}×{h} image as a new layer"), false);
            }
            Err(e) => self.set_status(format!("Paste failed: {e}"), true),
        }
    }

    fn handle_clipboard_keys(&mut self, ctx: &egui::Context) {
        let mut copy = false;
        let mut paste = false;
        let mut cut = false;
        let shift = ctx.input(|i| i.modifiers.shift);
        for event in ctx.input(|i| i.events.clone()) {
            match event {
                // Ctrl+Alt+C arrives as Copy too; that one is Canvas Size.
                egui::Event::Copy => copy |= !ctx.input(|i| i.modifiers.alt),
                egui::Event::Cut => cut = true,
                egui::Event::Key { key: egui::Key::V, pressed, .. } => {
                    paste |= !pressed && !self.v_down;
                    self.v_down = pressed;
                }
                _ => {}
            }
        }
        let busy = self.screen != Screen::Editor
            || !matches!(self.dialog, Dialog::None)
            || self.editing_shape()
            || self.style_editor.is_some()
            || ctx.wants_keyboard_input();
        if busy {
            return;
        }
        if cut {
            self.cut_layer();
        }
        if copy {
            self.copy_layer(shift);
        }
        if paste {
            self.paste_clipboard(shift);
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
            || self.editing_shape()
            || self.style_editor.is_some()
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

        self.leave_document();
        // UML: GUI -> Eng : runProject() -> Config::readConfig() -> projectRunning
        match self.engine.run_project(spec) {
            Ok(_engine_cfg) => {
                // Part of the new document, so not an undo step.
                if let Some(active) = self.engine.active.as_mut() {
                    active.meta.resolution = self.new_doc.resolution();
                }
                self.enter_new_project(ctx);
                self.set_status("Project created — ready to edit", false);
            }
            Err(e) => {
                self.canvas_error = Some(e.to_string());
            }
        }
    }

    fn open_image_file(&mut self, path: &std::path::Path, ctx: &egui::Context) {
        self.leave_document();
        match self.engine.open_image(path) {
            Ok(()) => {
                self.enter_new_project(ctx);
                self.set_status(format!("Opened {}", path.display()), false);
            }
            Err(e) => self.set_status(format!("Could not open the image: {e}"), true),
        }
    }

    /// Resets the editor for the project the engine has just created.
    fn enter_new_project(&mut self, ctx: &egui::Context) {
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
        self.pan = Vec2::ZERO;
        self.zoom = self.fit_zoom_for_default();
        self.last_saved_label = None;
        self.adjustments = Adjustments::default();
        self.blur_radius = 0;
        self.transform = None;
        self.view = View::Picture;
        self.screen = Screen::Editor;
    }

    fn open_existing_project(&mut self, id: &str, ctx: &egui::Context) {
        self.leave_document();
        match self.engine.open_project(id) {
            Ok(_cfg) => {
                if let Ok(layout) = self.engine.config_store.read_layout_config() {
                    self.layout = layout;
                    apply_photoshop_theme(ctx, self.layout.dark_mode);
                }
                self.canvas_texture = None;
                self.force_full_upload = true;
                self.pan = Vec2::ZERO;
                self.zoom = self.fit_zoom_for_default();
                self.last_saved_label =
                    Some(format!("Opened at {}", Local::now().format("%H:%M:%S")));
                self.adjustments = Adjustments::default();
                self.blur_radius = 0;
                self.transform = None;
                self.restore_view();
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

    /// Applies work in progress and remembers the view before another document shows.
    fn leave_document(&mut self) {
        self.finish_type();
        self.end_warp(true);
        if self.transform.is_some() {
            self.commit_transform();
        }
        if self.engine.active.as_ref().is_some_and(|a| a.has_live_preview()) {
            self.engine.commit_live_preview();
        }
        self.adjustments = Adjustments::default();
        self.blur_radius = 0;
        self.mask_edit = None;
        if let Some(a) = &self.engine.active {
            self.views.insert(a.meta.id.clone(), (self.zoom, self.pan, self.view_angle));
        }
    }

    fn restore_view(&mut self) {
        let Some(a) = &self.engine.active else { return };
        match self.views.get(&a.meta.id) {
            Some(&(zoom, pan, angle)) => (self.zoom, self.pan, self.view_angle) = (zoom, pan, angle),
            None => (self.zoom, self.pan, self.view_angle) = (self.fit_zoom_for_default(), Vec2::ZERO, 0.0),
        }
        self.canvas_texture = None;
        self.force_full_upload = true;
    }

    /// Window > Arrange > Match: gives the other documents this one's zoom and/or position.
    fn match_views(&mut self, zoom: bool, location: bool) {
        let fit = self.fit_zoom_for_default();
        for (_, id) in self.engine.parked_tabs() {
            let view = self.views.entry(id).or_insert((fit, Vec2::ZERO, 0.0));
            if zoom {
                view.0 = self.zoom;
            }
            if location {
                view.1 = self.pan;
            }
        }
    }

    fn switch_document(&mut self, tab: usize) {
        self.leave_document();
        self.tile_textures.clear();
        self.engine.switch_to(tab);
        self.restore_view();
    }

    /// One tab per open document, shown once there is more than one.
    fn document_tabs(&mut self, ui: &mut egui::Ui) {
        let names = self.engine.document_names();
        if names.len() < 2 {
            return;
        }
        let shown = self.engine.slot;
        ui.horizontal_wrapped(|ui| {
            for (tab, name) in names.iter().enumerate() {
                if ui.selectable_label(tab == shown, name).clicked() && tab != shown {
                    self.switch_document(tab);
                }
            }
        });
    }

    /// The canvas area: one document, or all of them in equal columns.
    fn document_area(&mut self, ui: &mut egui::Ui) {
        let count = self.engine.document_names().len();
        if !self.tiled || count < 2 {
            self.render_canvas_viewport(ui);
            return;
        }
        let area = ui.available_rect_before_wrap();
        let columns = if self.tiled_grid { (count as f32).sqrt().ceil() as usize } else if self.tiled_rows { 1 } else { count };
        let step = Vec2::new(area.width() / columns as f32, area.height() / count.div_ceil(columns) as f32);
        let stacked = self.tiled_stacked;
        let column = |tab: usize| {
            if stacked {
                let half = area.width() / 2.0;
                if tab == 0 {
                    return Rect::from_min_size(area.min, Vec2::new(half - 4.0, area.height() - 4.0));
                }
                let h = area.height() / (count - 1) as f32;
                return Rect::from_min_size(area.min + Vec2::new(half, h * (tab - 1) as f32), Vec2::new(half - 4.0, h - 4.0));
            }
            let corner = area.min + Vec2::new(step.x * (tab % columns) as f32, step.y * (tab / columns) as f32);
            Rect::from_min_size(corner, step - Vec2::splat(4.0))
        };
        let names = self.engine.document_names();
        if self.tile_textures.len() != count - 1 {
            self.tile_textures = self.engine.parked_pictures().into_iter().map(|(_, id, w, h, pixels)| {
                let image = ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &pixels);
                let texture = ui.ctx().load_texture(format!("tile-{id}"), image, TextureOptions::LINEAR);
                (id, texture)
            }).collect();
        }
        let mut go = None;
        for (tab, id) in self.engine.parked_tabs() {
            let rect = column(tab);
            let response = ui.interact(rect, egui::Id::new(("tile", tab)), Sense::click());
            if let Some(texture) = self.tile_textures.get(&id) {
                let size = texture.size_vec2();
                let size = size * (rect.width() / size.x).min(rect.height() / size.y).min(1.0);
                let whole = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
                ui.painter().image(texture.id(), Rect::from_center_size(rect.center(), size), whole, Color32::WHITE);
            }
            ui.painter().text(rect.center_top() + Vec2::new(0.0, 10.0), egui::Align2::CENTER_CENTER, &names[tab], egui::FontId::proportional(13.0), ui.visuals().text_color());
            if response.clicked() {
                go = Some(tab);
            }
        }
        ui.scope_builder(egui::UiBuilder::new().max_rect(column(self.engine.slot)), |ui| self.render_canvas_viewport(ui));
        if let Some(tab) = go {
            self.switch_document(tab);
        }
    }

    /// Title of the document tab, e.g. "name @ 50.0% (RGB/8*)".
    fn document_title(&self) -> Option<String> {
        let a = self.engine.active.as_ref()?;
        let mark = if a.dirty { "*" } else { "" };
        let rec = if a.timelapse.as_ref().is_some_and(|t| t.recording) { "\u{25cf} " } else { "" };
        Some(format!("{rec}{} @ {:.1}% (RGB/8{mark})", a.meta.name, self.zoom * 100.0))
    }

    /// View > Print Size, taking the screen as 96 points to the inch.
    fn print_size(&mut self) {
        if let Some(meta) = self.engine.check_project() {
            self.zoom = (96.0 / meta.resolution).clamp(0.05, 16.0);
            self.pan = Vec2::ZERO;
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

    /// Finishes a transform or preview that is still open, so a save includes it.
    fn settle_edits(&mut self) {
        self.end_warp(true);
        if self.transform.is_some() {
            self.commit_transform();
        }
        if self.engine.active.as_ref().is_some_and(|a| a.has_live_preview()) {
            self.engine.commit_live_preview();
            self.adjustments = Adjustments::default();
            self.blur_radius = 0;
        }
    }

    fn save_as(&mut self, path: PathBuf) {
        let path = if path.extension().is_none() { path.with_extension("psd") } else { path };
        self.settle_edits();
        match self.engine.save_as(&path, self.export_quality) {
            Ok(()) => {
                self.set_status(format!("Saved {}", path.display()), false);
                self.refresh_projects();
            }
            Err(e) => self.set_status(format!("Save failed: {e}"), true),
        }
    }

    fn perform_save(&mut self) {
        self.settle_edits();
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
        self.end_warp(save);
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
                if then == AfterClose::Exit && self.engine.active.is_none() {
                    self.perform_stop_engine_and_exit(ctx);
                } else if self.engine.active.is_some() {
                    // Other documents stay open: show the next one.
                    self.restore_view();
                    self.screen = Screen::Editor;
                    if matches!(then, AfterClose::Exit | AfterClose::All) {
                        self.dialog = Dialog::ConfirmCloseProject { then };
                    }
                } else {
                    if then == AfterClose::Open {
                        self.open_native_file_dialog(FileDialogKind::Open);
                    }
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
                "Workspace saved",
                false,
            ),
            Err(e) => self.set_status(format!("Failed to save layout: {e}"), true),
        }
    }

    fn open_native_file_dialog(&mut self, kind: FileDialogKind) {
        if self.file_dialog_rx.is_some() {
            return;
        }
        let default_ext = match kind {
            FileDialogKind::SaveAs | FileDialogKind::SaveCopy => "psd".to_string(),
            FileDialogKind::Timelapse => "mp4".to_string(),
            FileDialogKind::Pdf => "pdf".to_string(),
            _ => self.export_extension.clone().unwrap_or_else(|| self.engine.config.default_export_format.clone()),
        };
        let project_name = self
            .engine
            .check_project()
            .map(|m| m.name.replace(' ', "_"))
            .unwrap_or_else(|| "export".into());

        let pictures = dirs::picture_dir().or_else(dirs::home_dir).unwrap_or_else(|| PathBuf::from("."));
        let folder = if matches!(kind, FileDialogKind::Export) { export_as::start_folder(&self.engine.config, pictures) } else { pictures };
        let (tx, rx) = mpsc::channel();
        self.file_dialog_rx = Some(rx);

        thread::spawn(move || {
            let path = match kind {
                FileDialogKind::Import | FileDialogKind::Open | FileDialogKind::Place => run_open_dialog(),
                FileDialogKind::Lut => run_lut_dialog(),
                FileDialogKind::Presentation | FileDialogKind::Slices | FileDialogKind::ProcessFrom | FileDialogKind::ProcessTo => run_folder_dialog(),
                FileDialogKind::Export | FileDialogKind::SaveAs | FileDialogKind::SaveCopy | FileDialogKind::Timelapse | FileDialogKind::Pdf => {
                    let title = match kind {
                        FileDialogKind::SaveAs => "Save As",
                        FileDialogKind::SaveCopy => "Save a Copy",
                        FileDialogKind::Timelapse => "Export Timelapse",
                        FileDialogKind::Pdf => "Export as PDF",
                        _ => "Export Image",
                    };
                    let start = folder.join(format!("{project_name}.{default_ext}"));
                    run_save_dialog(&start, title)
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
                FileDialogKind::Open => self.open_image_file(&path, ctx),
                FileDialogKind::SaveAs => self.save_as(path),
                FileDialogKind::SaveCopy => {
                    let path = if path.extension().is_none() { path.with_extension("psd") } else { path };
                    self.settle_edits();
                    match self.engine.save_copy(&path, self.export_quality) {
                        Ok(()) => self.set_status(format!("Saved a copy to {}", path.display()), false),
                        Err(e) => self.set_status(format!("Save failed: {e}"), true),
                    }
                }
                FileDialogKind::Timelapse => self.export_timelapse_to(path),
                FileDialogKind::Pdf => match self.engine.export_pdf(&path) {
                    Ok(()) => self.set_status(format!("Saved {}", path.display()), false),
                    Err(e) => self.set_status(e.to_string(), true),
                },
                FileDialogKind::Presentation | FileDialogKind::Slices | FileDialogKind::ProcessFrom | FileDialogKind::ProcessTo => self.folder_picked(res.kind, path),
                FileDialogKind::Lut => match self.engine.color_lookup(&path) {
                    Ok(()) => self.force_full_upload = true,
                    Err(e) => self.set_status(e.to_string(), true),
                },
                FileDialogKind::Place => self.place_file(&path),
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
                        path.with_extension(self.export_extension.as_ref().unwrap_or(&self.engine.config.default_export_format))
                    } else {
                        path
                    };
                    match self.engine.export_with_options(&path, self.export_quality, self.export_progressive) {
                        Ok(()) => {
                            self.set_status(format!("Exported to {}", path.display()), false);
                            if let Some(folder) = path.parent() {
                                self.engine.config.last_export_folder = folder.display().to_string();
                                if let Err(e) = self.engine.config_store.save_engine_config(&self.engine.config) {
                                    self.set_status(format!("Exported, but the folder was not remembered: {e}"), true);
                                }
                            }
                        }
                        Err(e) => self.set_status(format!("Export failed: {e}"), true),
                    }
                }
            }
        }
    }

    fn show_view(&mut self, view: View) {
        self.view = view;
        self.force_full_upload = true;
    }

    /// Turns composited pixels into what the current view shows.
    fn apply_view(&self, pixels: &mut [u8]) {
        let Some(active) = self.engine.active.as_ref() else { return };
        let width = active.meta.width as usize;
        match self.view {
            View::Picture => {}
            View::Channel(c) => pixels.chunks_exact_mut(4).for_each(|p| {
                let v = p[c];
                p[..3].fill(v);
            }),
            View::Alpha(n) => {
                let Some(mask) = active.channels.get(n).and_then(|c| c.mask.as_ref()) else { return };
                for (i, p) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    let v = mask.coverage((i % width) as i32, (i / width) as i32);
                    p.copy_from_slice(&[v, v, v, 255]);
                }
            }
            View::Mask => {
                let Some(mask) = active.current_layer().and_then(|l| l.mask.as_ref()) else { return };
                for (i, p) in pixels.chunks_exact_mut(4).enumerate() {
                    let v = mask.value((i % width) as i32, (i / width) as i32);
                    p.copy_from_slice(&[v, v, v, 255]);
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

        // A channel or mask view cannot be patched in part.
        let repaint = self.view != View::Picture && active.dirty_rect.is_some();
        if self.force_full_upload || self.canvas_texture.is_none() || repaint {
            let mut pixels = active.composite().to_vec();
            active.dirty_rect = None;
            self.apply_view(&mut pixels);
            let image = ColorImage::from_rgba_unmultiplied([w, h], &pixels);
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
        if self.size_dialog.is_some() || self.export_dialog.is_some() {
            return;
        }
        if !matches!(self.dialog, Dialog::None) {
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.dialog = Dialog::None;
            }
            return;
        }

        // Warp takes Enter and Escape; other shortcuts wait until it ends.
        if self.warp.is_some() {
            if ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
                self.end_warp(true);
            } else if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.end_warp(false);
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

        // With the Pen, these keys work on the path while there is one.
        if !typing && self.tool == ToolKind::Pen && self.engine.active.as_ref().is_some_and(|a| a.path.is_some()) {
            if ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
                self.path_to_selection();
                return;
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                if let Some(a) = self.engine.active.as_mut() {
                    a.path = None;
                }
                return;
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Backspace) && i.modifiers.is_none()) {
                self.remove_last_anchor();
                return;
            }
        }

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
        if ctrl && !shift && pressed(egui::Key::O) && !typing {
            self.open_picture();
            return;
        }
        if ctrl && !shift && pressed(egui::Key::N) && self.screen != Screen::CanvasPicker {
            self.new_project();
            return;
        }

        if self.screen != Screen::Editor || typing {
            return;
        }
        if self.handle_parity_keys(ctx) {
            return;
        }
        if !ctrl && !alt && !shift && pressed(egui::Key::F) {
            self.set_screen_mode(ctx, self.screen_mode.next());
            return;
        }
        if self.screen_mode == ScreenMode::Full && pressed(egui::Key::Escape) {
            self.set_screen_mode(ctx, ScreenMode::Standard);
            return;
        }
        // Ctrl+2 shows the picture again; Ctrl+3, 4 and 5 show one channel.
        let views = [(egui::Key::Num2, View::Picture), (egui::Key::Num3, View::Channel(0)), (egui::Key::Num4, View::Channel(1)), (egui::Key::Num5, View::Channel(2))];
        for (key, view) in views {
            if ctrl && !shift && pressed(key) {
                self.show_view(view);
                return;
            }
        }
        if ctrl && alt && pressed(egui::Key::F) {
            let done = self.engine.last_filter_again();
            self.report(done);
            return;
        }
        let direct = [
            (egui::Key::I, false, crate::filters::Filter::Invert),
            (egui::Key::L, false, crate::filters::Filter::Levels(0, 100, 255)),
            (egui::Key::M, false, crate::filters::Filter::Curves(crate::filters::CURVE_INPUTS)),
            (egui::Key::U, false, crate::filters::Filter::HueSaturation(0, 0, 0)),
            (egui::Key::U, true, crate::filters::Filter::Desaturate),
            (egui::Key::L, true, crate::filters::Filter::AutoTone),
            (egui::Key::B, true, crate::filters::Filter::AutoColor),
        ];
        for (key, needs_shift, filter) in direct {
            if ctrl && shift == needs_shift && pressed(key) {
                self.start_filter(filter);
                return;
            }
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
            self.fit_on_screen();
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
        if ctrl && pressed(egui::Key::K) {
            self.open_preferences();
        }
        if ctrl && shift && pressed(egui::Key::S) {
            self.open_native_file_dialog(FileDialogKind::SaveAs);
            return;
        }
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
        if ctrl && alt && pressed(egui::Key::Z) {
            if self.engine.toggle_last_state() {
                self.force_full_upload = true;
            }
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
        if ctrl && pressed(egui::Key::Semicolon) {
            if ctx.input(|i| i.modifiers.alt) {
                self.lock_guides = !self.lock_guides;
            } else {
                self.show_guides = !self.show_guides;
            }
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

        if shift && pressed(egui::Key::F5) {
            self.start_fill();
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

        // With a selection, Delete and Backspace clear what is selected.
        let selected = self.engine.active.as_ref().is_some_and(|a| a.selection.is_some());
        if selected && (pressed(egui::Key::Delete) || pressed(egui::Key::Backspace)) {
            match self.engine.clear_active_layer() {
                Ok(()) => self.force_full_upload = true,
                Err(e) => self.set_status(e.to_string(), true),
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

        if self.handle_selection_keys(ctx) {
            return;
        }

        // Single-key Photoshop tool & color shortcuts
        if !ctrl && !alt {
            if pressed(egui::Key::X) {
                self.swap_fg_bg();
            } else if pressed(egui::Key::D) {
                self.reset_fg_bg();
            } else if pressed(egui::Key::M) {
                self.select_tool(self.last_marquee_tool);
            } else if pressed(egui::Key::L) {
                if !matches!(self.tool, ToolKind::Lasso | ToolKind::PolygonLasso) {
                    self.select_tool(ToolKind::Lasso);
                }
            } else if pressed(egui::Key::W) {
                self.select_tool(ToolKind::MagicWand);
            } else if pressed(egui::Key::C) {
                self.select_tool(ToolKind::Crop);
            } else if pressed(egui::Key::V) {
                self.select_tool(ToolKind::Move);
            } else if pressed(egui::Key::S) {
                self.select_tool(ToolKind::CloneStamp);
            } else if pressed(egui::Key::J) {
                self.select_tool(if ctx.input(|i| i.modifiers.shift) { ToolKind::Healing } else { ToolKind::Remove });
            } else if pressed(egui::Key::P) {
                self.select_tool(ToolKind::Pen);
            } else if pressed(egui::Key::T) {
                self.select_tool(ToolKind::Type);
            } else if pressed(egui::Key::B) {
                self.select_tool(ToolKind::Brush);
            } else if pressed(egui::Key::E) {
                self.select_tool(ToolKind::Eraser);
            } else if pressed(egui::Key::G) {
                self.select_tool(self.last_fill_tool);
            } else if pressed(egui::Key::I) {
                self.select_tool(ToolKind::Eyedropper);
            } else if pressed(egui::Key::U) {
                self.select_tool(self.last_shape_tool);
            } else if pressed(egui::Key::O) {
                self.select_tool(self.last_tone_tool);
            } else if !ctrl && pressed(egui::Key::R) {
                self.select_tool(ToolKind::RotateView);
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


    fn set_screen_mode(&mut self, ctx: &egui::Context, mode: ScreenMode) {
        self.screen_mode = mode;
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(mode != ScreenMode::Standard));
    }

    fn render_editor_screen(&mut self, ctx: &egui::Context) {
        self.ensure_canvas_texture(ctx);
        // Full screen shows the picture alone on black.
        if self.screen_mode == ScreenMode::Full {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.fill(Color32::BLACK))
                .show(ctx, |ui| self.render_canvas_viewport(ui));
            return;
        }

        // 1. Photoshop-style Top Menu Bar (File / Edit / Image / Layer / View)
        egui::TopBottomPanel::top("ps_menu_bar")
            .frame(egui::Frame::side_top_panel(&ctx.style()).inner_margin(egui::Margin::symmetric(8, 3)))
            .show(ctx, |ui| {
                egui::menu::bar(ui, |ui| {
                    if self.editing_shape() {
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
                        if ui.button("Save As...\tCtrl+Shift+S").clicked() {
                            ui.close_menu();
                            self.open_native_file_dialog(FileDialogKind::SaveAs);
                        }
                        if ui.button("Open...\tCtrl+O").clicked() {
                            ui.close_menu();
                            self.open_picture();
                        }
                        let recent = self.engine.recent_files();
                        ui.add_enabled_ui(!recent.is_empty(), |ui| {
                            ui.menu_button("Open Recent", |ui| {
                                for path in &recent {
                                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                                    if ui.button(name).on_hover_text(path.display().to_string()).clicked() {
                                        ui.close_menu();
                                        let ctx = ui.ctx().clone();
                                        self.open_image_file(path, &ctx);
                                    }
                                }
                            });
                        });
                        if ui.button("Save a Copy\u{2026}").clicked() {
                            ui.close_menu();
                            self.open_native_file_dialog(FileDialogKind::SaveCopy);
                        }
                        if ui.button("Revert").clicked() {
                            ui.close_menu();
                            self.settle_edits();
                            match self.engine.revert() {
                                Ok(()) => self.force_full_upload = true,
                                Err(e) => self.set_status(e.to_string(), true),
                            }
                        }
                        if ui.button("Place Embedded\u{2026}").clicked() {
                            ui.close_menu();
                            self.open_native_file_dialog(FileDialogKind::Place);
                        }
                        if ui.button("Import Image...").clicked() {
                            ui.close_menu();
                            self.open_native_file_dialog(FileDialogKind::Import);
                        }
                        if ui.add(egui::Button::new("Export As...").shortcut_text("Ctrl+Alt+Shift+W")).clicked() {
                            ui.close_menu();
                            self.open_export_dialog();
                        }
                        for (label, kind) in [
                            ("Export as PDF...", FileDialogKind::Pdf),
                            ("PDF Presentation (from folder)...", FileDialogKind::Presentation),
                            ("Export Slices...", FileDialogKind::Slices),
                        ] {
                            if ui.button(label).clicked() {
                                ui.close_menu();
                                self.open_native_file_dialog(kind);
                            }
                        }
                        if ui.button("Image Processor...").clicked() {
                            ui.close_menu();
                            self.processor = Some(Default::default());
                        }
                        if ui.button("Export Image...").clicked() {
                            ui.close_menu();
                            self.export_extension = None;
                            self.open_native_file_dialog(FileDialogKind::Export);
                        }
                        ui.separator();
                        if ui.button("Close Project\tCtrl+W").clicked() {
                            ui.close_menu();
                            self.dialog = Dialog::ConfirmCloseProject {
                                then: AfterClose::Projects,
                            };
                        }
                        if ui.button("Close All").clicked() {
                            ui.close_menu();
                            if self.engine.active.is_some() {
                                self.dialog = Dialog::ConfirmCloseProject { then: AfterClose::All };
                            }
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
                        if ui.button("Fade…\tCtrl+Shift+F").clicked() {
                            ui.close_menu();
                            self.start_fade();
                        }
                        if ui.add_enabled(can_undo || can_redo, egui::Button::new("Toggle Last State\tCtrl+Alt+Z")).clicked() {
                            ui.close_menu();
                            if self.engine.toggle_last_state() {
                                self.force_full_upload = true;
                            }
                        }
                        ui.separator();
                        for (label, what) in [("Cut\tCtrl+X", 0), ("Copy\tCtrl+C", 1), ("Copy Merged\tCtrl+Shift+C", 2), ("Paste\tCtrl+V", 3), ("Paste in Place\tCtrl+Shift+V", 4)] {
                            if ui.button(label).clicked() {
                                ui.close_menu();
                                match what {
                                    0 => self.cut_layer(),
                                    1 | 2 => {
                                        self.copy_layer(what == 2);
                                    }
                                    _ => self.paste_clipboard(what == 4),
                                }
                            }
                        }
                        ui.separator();
                        if ui.button("Keyboard Shortcuts\u{2026}").clicked() {
                            self.keymap.open = true;
                            ui.close_menu();
                        }
                        if ui.button("Define Pattern").clicked() {
                            match self.engine.define_pattern() {
                                Ok(()) => self.set_status("Pattern defined; use Edit > Fill", false),
                                Err(e) => self.set_status(e.to_string(), true),
                            }
                            ui.close_menu();
                        }
                        if ui.button("Fill…\tShift+F5").clicked() {
                            ui.close_menu();
                            self.start_fill();
                        }
                        let selected = self.engine.active.as_ref().is_some_and(|a| a.selection.is_some());
                        if ui.add_enabled(selected, egui::Button::new("Content-Aware Fill")).clicked() {
                            ui.close_menu();
                            self.start_content_fill();
                        }
                        if ui.button("Stroke\u{2026}").clicked() {
                            ui.close_menu();
                            self.start_amount(None);
                        }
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
                        if ui.button("Preferences...\tCtrl+K").clicked() {
                            ui.close_menu();
                            self.open_preferences();
                        }
                        ui.separator();
                        if ui.button("Free Transform\tCtrl+T").clicked() {
                            ui.close_menu();
                            self.begin_transform();
                        }
                        ui.menu_button("Transform", |ui| {
                            use warp_ui::Corner;
                            if ui.button("Scale").clicked() {
                                ui.close_menu();
                                self.begin_transform();
                            }
                            for (label, kind) in [("Skew", Corner::Skew), ("Distort", Corner::Distort), ("Perspective", Corner::Perspective)] {
                                if ui.button(label).clicked() {
                                    ui.close_menu();
                                    self.begin_distort(kind);
                                }
                            }
                        });
                        if ui.button("Puppet Warp").clicked() {
                            ui.close_menu();
                            self.begin_puppet_warp();
                        }
                        if ui.button("Warp").clicked() {
                            ui.close_menu();
                            self.begin_warp();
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
                        self.image_menu_items(ui);
                        if ui.button("Duplicate").clicked() {
                            ui.close_menu();
                            let done = self.engine.duplicate_document();
                            self.report(done);
                        }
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
                        if ui.button("New Gradient Fill Layer").clicked() {
                            ui.close_menu();
                            self.add_gradient_fill_layer();
                        }
                        let typed = self.engine.active.as_ref().and_then(|a| a.current_layer()).is_some_and(|l| l.text.is_some());
                        if ui.add_enabled(typed, egui::Button::new("Rasterize Type")).clicked() {
                            self.finish_type();
                            self.engine.rasterize_type();
                            ui.close_menu();
                        }
                        ui.menu_button("Layer Style", |ui| self.layer_style_menu(ui));
                        self.layer_menu_items(ui);
                        ui.separator();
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

                    ui.menu_button("Type", |ui| {
                        if ui.add(egui::Button::new("Type Tool").shortcut_text("T")).clicked() {
                            ui.close_menu();
                            self.select_tool(ToolKind::Type);
                        }
                        let typed = self.engine.active.as_ref().and_then(|a| a.current_layer()).is_some_and(|l| l.text.is_some());
                        if ui.add_enabled(typed, egui::Button::new("Rasterize Type")).clicked() {
                            self.finish_type();
                            self.engine.rasterize_type();
                            self.force_full_upload = true;
                            ui.close_menu();
                        }
                    });
                    self.select_menu(ui);
                    self.filter_menu(ui);

                    ui.menu_button("View", |ui| {
                        if ui.button("Zoom In\tCtrl++").clicked() {
                            self.zoom = (self.zoom * 1.25).min(16.0);
                        }
                        if ui.button("Zoom Out\tCtrl+-").clicked() {
                            self.zoom = (self.zoom / 1.25).max(0.05);
                        }
                        if ui.button("Fit on Screen\tCtrl+0").clicked() {
                            self.fit_on_screen();
                        }
                        if ui.button("100%\tCtrl+1").clicked() {
                            self.zoom = 1.0;
                            self.pan = Vec2::ZERO;
                        }
                        if ui.button("200%").clicked() {
                            self.zoom = 2.0;
                            self.pan = Vec2::ZERO;
                        }
                        if ui.button("Print Size").clicked() {
                            self.print_size();
                        }
                        ui.separator();
                        ui.menu_button("Screen Mode", |ui| {
                            for (mode, label) in ScreenMode::ALL {
                                if ui.radio(self.screen_mode == mode, label).clicked() {
                                    self.set_screen_mode(ui.ctx(), mode);
                                    ui.close_menu();
                                }
                            }
                        });
                        ui.separator();
                        ui.checkbox(&mut self.layout.show_rulers, "Rulers\tCtrl+R");
                        ui.checkbox(&mut self.layout.show_grid, "Grid\tCtrl+'");
                        self.guides_menu(ui);
                        ui.checkbox(&mut self.pattern_preview, "Pattern Preview");
                        ui.checkbox(&mut self.view_flip, "Flip Horizontal");
                        self.compare_menu(ui);
                        if ui.checkbox(&mut self.layout.snap, "Snap to Canvas").changed() {
                            let on = if self.layout.snap { "on" } else { "off" };
                            match self.engine.config_store.save_layout_config(&self.layout) {
                                Ok(()) => self.set_status(format!("Snap to canvas {on}"), false),
                                Err(e) => self.set_status(format!("Failed to save setting: {e}"), true),
                            }
                        }
                        ui.separator();
                        ui.checkbox(&mut self.layout.show_tools_panel, "Tools Rail");
                        ui.checkbox(&mut self.layout.show_layers_panel, "Panels");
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

                    self.window_menu(ui);
                    ui.menu_button("Help", |ui| {
                        ui.menu_button("Keyboard Shortcuts", |ui| {
                            egui::Grid::new("help_keys").striped(true).show(ui, |ui| {
                                for (keys, action) in HELP_KEYS {
                                    ui.monospace(keys);
                                    ui.label(action);
                                    ui.end_row();
                                }
                            });
                        });
                        ui.label(format!("PhotoRust {}", env!("CARGO_PKG_VERSION")));
                    });
                });
            });

        // 2. Photoshop-style Horizontal Tool Options Bar
        if self.layout.show_options_bar && !self.panels_hidden {
        egui::TopBottomPanel::top("ps_options_bar")
            .frame(
                egui::Frame::side_top_panel(&ctx.style())
                    .fill(if self.layout.dark_mode {
                        Color32::from_gray(83)
                    } else {
                        Color32::from_rgb(236, 236, 236)
                    })
                    .inner_margin(egui::Margin::symmetric(12, 9)),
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
                            self.brush_picker(ui);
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
                            ui.add(percent_slider(&mut self.brush_opacity));
                            ui.separator();
                            ui.label("Hardness:");
                            ui.add(percent_slider(&mut self.brush_hardness));
                            ui.separator();
                            ui.label("Flow:");
                            ui.add(percent_slider(&mut self.brush_flow));
                            ui.label("Smoothing:");
                            ui.add(egui::Slider::new(&mut self.brush_smoothing, 0.0..=1.0).custom_formatter(|v, _| format!("{:.0}%", v * 100.0)).custom_parser(|s| s.trim().trim_end_matches('%').parse::<f64>().ok().map(|v| v / 100.0)));
                        }
                        ToolKind::Gradient => {
                            ui.label("Opacity:");
                            ui.add(percent_slider(&mut self.brush_opacity));
                            for (style, name) in GradientStyle::ALL {
                                ui.selectable_value(&mut self.tone.style, style, name);
                            }
                            ui.checkbox(&mut self.tone.reverse, "Reverse");
                            ui.toggle_value(&mut self.tone.editing, "Edit Gradient");
                        }
                        ToolKind::Dodge | ToolKind::Burn | ToolKind::Sponge | ToolKind::Blur | ToolKind::Sharpen | ToolKind::Smudge => {
                            ui.label("Size:");
                            ui.add(egui::Slider::new(&mut self.brush_size, 1.0..=500.0).logarithmic(true).suffix(" px"));
                            ui.label(match self.tool { ToolKind::Sponge => "Flow:", ToolKind::Dodge | ToolKind::Burn => "Exposure:", _ => "Strength:" });
                            ui.add(percent_slider(&mut self.brush_opacity));
                            ui.label("Hardness:");
                            ui.add(percent_slider(&mut self.brush_hardness));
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
                        ToolKind::Crop => self.crop_options(ui),
                        ToolKind::Slice => {
                            ui.label("Drag to add a slice. Esc removes all. File > Export Slices saves them.");
                        }
                        ToolKind::PerspectiveCrop => {
                            ui.label("Click four corners clockwise from the top left, then press Enter. Esc clears.");
                        }
                        ToolKind::Pen => {
                            if ui.button("Make Selection").on_hover_text("Ctrl+Enter").clicked() {
                                self.path_to_selection();
                            }
                            if ui.button("Clear Path").on_hover_text("Esc").clicked()
                                && let Some(a) = self.engine.active.as_mut()
                            {
                                a.path = None;
                            }
                        }
                        ToolKind::MarqueeRect | ToolKind::MarqueeEllipse | ToolKind::MarqueeRow | ToolKind::MarqueeColumn => {
                            self.marquee_options(ui);
                        }
                        ToolKind::Lasso | ToolKind::PolygonLasso | ToolKind::MagicWand | ToolKind::QuickSelect | ToolKind::ObjectSelect => self.marquee_options(ui),
                        ToolKind::CloneStamp | ToolKind::Healing | ToolKind::Remove => self.retouch_options(ui),
                        ToolKind::Type => self.type_options(ui),
                        ToolKind::Hand => {
                            ui.label(RichText::new("Drag canvas to pan").weak().size(11.5));
                        }
                        ToolKind::RotateView => {
                            let mut degrees = self.view_angle.to_degrees();
                            ui.label("Angle:");
                            if ui.add(egui::DragValue::new(&mut degrees).range(-180.0..=180.0).suffix("°").max_decimals(1)).changed() {
                                self.view_angle = degrees.to_radians();
                            }
                            if ui.button("Reset View").clicked() {
                                self.view_angle = 0.0;
                            }
                        }
                        ToolKind::Zoom => {
                            ui.label(
                                RichText::new("Click to zoom in  •  Alt+Click to zoom out")
                                    .weak()
                                    .size(11.5),
                            );
                        }
                    }

                    if !self.editing_shape() {
                        self.top_right_icons(ui);
                    }

                    if self.warp.is_some() {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button(RichText::new("Apply (Enter)").strong()).clicked() {
                                self.end_warp(true);
                            }
                            if ui.button("Cancel (Esc)").clicked() {
                                self.end_warp(false);
                            }
                        });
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
        }

        // 3. Bottom Status Bar (Photoshop style: zoom %, RGB/8, saved timestamp)
        if self.layout.show_status_bar {
            self.render_status_bar(ctx);
        }

        // 4. Left Narrow Vertical Tool Rail (Photoshop style, ~48px wide)
        if self.layout.show_tools_panel && !self.panels_hidden {
            let side = if self.layout.tools_on_right { egui::panel::Side::Right } else { egui::panel::Side::Left };
            egui::SidePanel::new(side, "ps_tool_rail")
                .resizable(false)
                .exact_width(80.0)
                .frame(
                    egui::Frame::side_top_panel(&ctx.style())
                        .fill(if self.layout.dark_mode {
                            Color32::from_gray(83)
                        } else {
                            Color32::from_rgb(232, 232, 232)
                        })
                        .inner_margin(egui::Margin::symmetric(6, 8)),
                )
                .show(ctx, |ui| {
                    if self.editing_shape() {
                        ui.disable();
                    }
                    self.render_vertical_tool_rail(ui);
                });
        }

        if self.layout.show_layers_panel && !self.panels_hidden {
            egui::SidePanel::right("ps_panel_strip").resizable(false).exact_width(40.0).show(ctx, |ui| self.panel_strip(ui));
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::central_panel(&ctx.style()).fill(if self.layout.dark_mode {
                Color32::from_rgb(40, 40, 40)
            } else {
                Color32::from_rgb(205, 205, 205)
            }))
            .show(ctx, |ui| {
                self.render_workspace(ui);
            });
    }

    fn render_vertical_tool_rail(&mut self, ui: &mut egui::Ui) {
        use RailItem::{Group, Later, Marquee, Shapes, Tool};
        const ROWS: [[RailItem; 2]; 10] = [
            [Tool(ToolKind::Move, "Move (V)"), Marquee],
            [Tool(ToolKind::Lasso, "Lasso (L): press L again for polygonal"), Group(&[ToolKind::MagicWand, ToolKind::QuickSelect, ToolKind::ObjectSelect])],
            [Group(&[ToolKind::Crop, ToolKind::PerspectiveCrop, ToolKind::Slice]), Tool(ToolKind::Eyedropper, "Eyedropper (I)")],
            [Group(&[ToolKind::Remove, ToolKind::Healing]), Tool(ToolKind::Brush, "Brush (B)")],
            [Tool(ToolKind::CloneStamp, "Clone Stamp (S)"), Tool(ToolKind::Eraser, "Eraser (E)")],
            [Group(&[ToolKind::Gradient, ToolKind::Fill]), Group(&[ToolKind::Smudge, ToolKind::Blur, ToolKind::Sharpen])],
            [Group(&[ToolKind::Dodge, ToolKind::Burn, ToolKind::Sponge]), Tool(ToolKind::Pen, "Pen (P): click for corners, drag for curves")],
            [Tool(ToolKind::Type, "Type (T)"), Later(Glyph::PathSelect, "Path Selection")],
            [Shapes, Group(&[ToolKind::Hand, ToolKind::RotateView])],
            [Tool(ToolKind::Zoom, "Zoom (Z)"), Later(Glyph::More, "More tools")],
        ];
        let size = Vec2::splat(32.0);
        ui.spacing_mut().item_spacing = Vec2::new(2.0, 1.0);
        for row in ROWS {
            ui.horizontal(|ui| {
                for item in row {
                    match item {
                        Tool(tool, tip) => self.tool_icon_btn(ui, size, tool, false, tip),
                        Later(glyph, name) => later_button(ui, size, glyph, name),
                        Shapes => self.shapes_button(ui, size),
                        Marquee => self.marquee_button(ui, size),
                        Group(tools) => self.group_button(ui, size, tools),
                    }
                }
            });
        }
        ui.add_space(12.0);
        self.rail_swatches(ui);
        ui.add_space(8.0);
        if ui.add(egui::Button::new(RichText::new("Add image").size(10.5)).wrap_mode(egui::TextWrapMode::Extend)).on_hover_text("Add an image from this device as a layer").clicked() {
            self.open_native_file_dialog(FileDialogKind::Import);
        }
    }

    /// Related tools share one button: click picks the shown one, right-click lists all.
    fn group_button(&mut self, ui: &mut egui::Ui, size: Vec2, tools: &[ToolKind]) {
        let key = egui::Id::new(("tool_group", tools[0].label()));
        let last = ui.data(|d| d.get_temp::<usize>(key)).unwrap_or(0);
        let shown = tools.iter().position(|&t| t == self.tool).unwrap_or(last);
        if shown != last {
            ui.data_mut(|d| d.insert_temp(key, shown));
        }
        let tool = tools[shown];
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("{} group", tools[0].label())));
        let response = response.on_hover_text(format!("{}: right-click for more", tool.label()));
        draw_tool_button_bg(ui, rect, self.tool == tool, response.hovered());
        draw_tool_icon(ui.painter(), rect, tool, self.tool == tool);
        draw_group_chevron(ui.painter(), rect);
        if response.clicked() {
            self.select_tool(tool);
        }
        response.context_menu(|ui| {
            for &t in tools {
                if ui.selectable_label(self.tool == t, t.label()).clicked() {
                    self.select_tool(t);
                    ui.close_menu();
                }
            }
        });
    }

    fn open_search(&mut self) {
        self.search = Some(Default::default());
    }

    /// Search and workspace at the right end of the options bar.
    fn top_right_icons(&mut self, ui: &mut egui::Ui) {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let icon = |ui: &mut egui::Ui, name: &'static str| {
                let (r, response) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
                response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name));
                let color = if response.hovered() { Color32::WHITE } else { ui.visuals().text_color() };
                (r, response.on_hover_text(name), Stroke::new(1.6_f32, color))
            };
            let (r, response, pen) = icon(ui, "Workspace");
            let frame = r.shrink(4.0);
            ui.painter().rect_stroke(frame, 2.0, pen, egui::StrokeKind::Inside);
            ui.painter().vline(frame.right() - 5.0, frame.y_range(), pen);
            let menu = egui::Id::new("workspace_menu");
            if response.clicked() {
                ui.memory_mut(|m| m.toggle_popup(menu));
            }
            egui::popup_below_widget(ui, menu, &response, egui::PopupCloseBehavior::CloseOnClick, |ui| {
                ui.set_min_width(150.0);
                if ui.button("Reset Workspace").clicked() {
                    self.reset_workspace();
                }
            });
            let (r, response, pen) = icon(ui, "Search");
            let c = r.center() - Vec2::splat(2.0);
            ui.painter().circle_stroke(c, 6.0, pen);
            ui.painter().line_segment([c + Vec2::splat(4.5), c + Vec2::splat(10.0)], pen);
            if response.clicked() {
                self.open_search();
            }
        });
    }

    /// The narrow column beside the panels: each icon shows or hides one panel.
    fn panel_strip(&mut self, ui: &mut egui::Ui) {
        use workspace::Panel;
        for panel in [Panel::History, Panel::Properties, Panel::Adjustments, Panel::Character] {
            let (r, response) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
            let open = self.dock.find_tab(&panel).is_some();
            let name = format!("{} panel", panel.label());
            response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, open, &name));
            if open || response.hovered() {
                ui.painter().rect_filled(r, 4.0, ui.visuals().widgets.hovered.bg_fill);
            }
            strip_icon(ui.painter(), r.center(), panel, ui.visuals().text_color());
            if response.on_hover_text(format!("Show or hide {}", panel.label())).clicked() {
                self.toggle_panel(panel);
            }
        }
    }

    /// Rectangle and ellipse share one button with a flyout.
    fn shapes_button(&mut self, ui: &mut egui::Ui, size: Vec2) {
        let active = matches!(self.tool, ToolKind::Rect | ToolKind::Ellipse);
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
        let resp = resp
            .on_hover_text("Shapes: Rectangle / Ellipse (U)");
        draw_tool_button_bg(ui, rect, active, resp.hovered());
        draw_tool_icon(ui.painter(), rect, self.last_shape_tool, active);
        draw_group_chevron(ui.painter(), rect);
        if resp.clicked() {
            self.select_tool(self.last_shape_tool);
            self.shapes_menu_open = !self.shapes_menu_open;
        } else if resp.hovered() {
            self.shapes_menu_open = true;
        }
        if !self.shapes_menu_open {
            return;
        }
        let area = egui::Area::new(egui::Id::new("shapes_flyout"))
            .fixed_pos(rect.right_top() + Vec2::new(6.0, 0.0))
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    for (tool, label) in [(ToolKind::Rect, "Rectangle (U)"), (ToolKind::Ellipse, "Ellipse (U)")] {
                        if ui.selectable_label(self.tool == tool, label).clicked() {
                            self.select_tool(tool);
                            self.shapes_menu_open = false;
                        }
                    }
                });
            });
        // Close when the pointer leaves both the button and the flyout.
        let bridge = Rect::from_min_max(rect.min, area.response.rect.max).expand(8.0);
        if !ui.input(|i| i.pointer.any_down())
            && ui.input(|i| i.pointer.hover_pos()).is_some_and(|p| !bridge.contains(p))
        {
            self.shapes_menu_open = false;
        }
    }

    /// Foreground and background squares with the small swap and reset controls.
    fn rail_swatches(&mut self, ui: &mut egui::Ui) {
        let (area, _) = ui.allocate_exact_size(Vec2::new(66.0, 62.0), Sense::hover());
        let bg_box = Rect::from_min_size(area.min + Vec2::new(23.0, 19.0), Vec2::splat(28.0));
        let fg_box = Rect::from_min_size(area.min + Vec2::new(9.0, 5.0), Vec2::splat(28.0));
        let swap_box = Rect::from_min_size(area.min + Vec2::new(47.0, 0.0), Vec2::splat(16.0));
        let reset_box = Rect::from_min_size(area.min + Vec2::new(2.0, 44.0), Vec2::splat(16.0));
        let click = |rect: Rect, id: &str, tip: &str| {
            ui.interact(rect, egui::Id::new(id), Sense::click())
                .on_hover_text(tip)
                .clicked()
        };
        let bg_clicked = click(bg_box, "bg_swatch", "Background color (click to edit)");
        let fg_clicked = click(fg_box, "fg_swatch", "Foreground color (click to edit)");
        let swap = click(swap_box, "swap_swatch", "Swap Foreground / Background (X)");
        let reset = click(reset_box, "reset_swatch", "Reset to Black / White (D)");
        let p = ui.painter();
        for (rect, c) in [(bg_box, self.bg_color), (fg_box, self.fg_color)] {
            p.rect_filled(rect, 3.0, Color32::from_rgb(c[0], c[1], c[2]));
            p.rect_stroke(rect, 3.0, Stroke::new(1.5_f32, Color32::from_gray(200)), egui::StrokeKind::Inside);
        }
        let pen = Stroke::new(1.3_f32, Color32::from_gray(215));
        let c = swap_box.center();
        let (a, corner, b) = (c + Vec2::new(-5.0, -3.0), c + Vec2::new(3.0, -3.0), c + Vec2::new(3.0, 5.0));
        p.add(egui::Shape::line(vec![a, corner, b], pen));
        for (tip, d1, d2) in [(a, Vec2::new(3.0, -3.0), Vec2::new(3.0, 3.0)), (b, Vec2::new(-3.0, -3.0), Vec2::new(3.0, -3.0))] {
            p.line_segment([tip, tip + d1], pen);
            p.line_segment([tip, tip + d2], pen);
        }
        let small = Vec2::splat(8.0);
        p.rect_filled(Rect::from_min_size(reset_box.min + Vec2::splat(6.0), small), 0.0, Color32::WHITE);
        p.rect_filled(Rect::from_min_size(reset_box.min + Vec2::splat(1.0), small), 0.0, Color32::BLACK);

        if fg_clicked || bg_clicked {
            self.editing_bg_swatch = bg_clicked;
            self.open_color_picker(bg_clicked);
        }
        if swap {
            self.swap_fg_bg();
        }
        if reset {
            self.reset_fg_bg();
        }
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
            .on_hover_text(tooltip);
        draw_tool_button_bg(ui, rect, active, resp.hovered());
        draw_tool_icon(ui.painter(), rect, tool, active);
        if has_group {
            draw_group_chevron(ui.painter(), rect);
        }
        if resp.clicked() {
            self.select_tool(tool);
            self.shapes_menu_open = false;
        }
    }

    fn render_color_panel(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let label = if self.editing_bg_swatch { "BG" } else { "FG" };
            if ui.small_button(label).on_hover_text("Toggle editing Foreground / Background").clicked() {
                self.editing_bg_swatch = !self.editing_bg_swatch;
            }
        });
                let active_color = if self.editing_bg_swatch {
                    &mut self.bg_color
                } else {
                    &mut self.fg_color
                };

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

    fn render_swatches_panel(&mut self, ui: &mut egui::Ui) {
        let current = if self.editing_bg_swatch { self.bg_color } else { self.fg_color };
        if let Some([r, g, b]) = self.swatch_row(ui, 20.0, current) {
            *(if self.editing_bg_swatch { &mut self.bg_color } else { &mut self.fg_color }) = [r, g, b, 255];
        }
    }

    /// The palette and the user's own swatches. Gives back the one clicked;
    /// a right click deletes one of the user's own.
    fn swatch_row(&mut self, ui: &mut egui::Ui, side: f32, current: [u8; 4]) -> Option<[u8; 3]> {
        let (mut picked, mut deleted) = (None, None);
        let fixed = PALETTE.iter().map(|&[r, g, b, _]| (None, [r, g, b]));
        let own = self.swatches.iter().enumerate().map(|(i, &rgb)| (Some(i), rgb));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(4.0);
            for (index, [r, g, b]) in fixed.chain(own) {
                let (rect, swatch) = ui.allocate_exact_size(Vec2::splat(side), Sense::click());
                let swatch = swatch;
                ui.painter().rect_filled(rect, 2.0, Color32::from_rgb(r, g, b));
                let edge = if current == [r, g, b, 255] { Color32::from_rgb(56, 189, 248) } else { Color32::from_gray(90) };
                ui.painter().rect_stroke(rect, 2.0, Stroke::new(1.5_f32, edge), egui::StrokeKind::Inside);
                if swatch.clicked() {
                    picked = Some([r, g, b]);
                }
                if let Some(i) = index {
                    swatch.context_menu(|ui| {
                        if ui.button("Delete Swatch").clicked() {
                            deleted = Some(i);
                            ui.close_menu();
                        }
                    });
                }
            }
        });
        if let Some(i) = deleted {
            self.delete_swatch(i);
        }
        picked
    }

    fn swatches_file(&self) -> std::path::PathBuf {
        self.engine.config_store.path().with_file_name("swatches.json")
    }

    fn load_swatches(&mut self) {
        if let Ok(text) = std::fs::read_to_string(self.swatches_file())
            && let Ok(saved) = serde_json::from_str(&text)
        {
            self.swatches = saved;
        }
    }

    fn save_swatches(&mut self) {
        let saved = serde_json::to_string(&self.swatches).map_err(std::io::Error::other).and_then(|text| std::fs::write(self.swatches_file(), text));
        if let Err(e) = saved {
            self.set_status(format!("Swatches were not saved: {e}"), true);
        }
    }

    fn add_swatch(&mut self, rgb: [u8; 3]) {
        if !self.swatches.contains(&rgb) {
            self.swatches.push(rgb);
            self.save_swatches();
        }
    }

    fn delete_swatch(&mut self, index: usize) {
        if index < self.swatches.len() {
            self.swatches.remove(index);
            self.save_swatches();
        }
    }

    fn render_canvas_viewport(&mut self, ui: &mut egui::Ui) {
        let full_rect = ui.available_rect_before_wrap();
        let ruler_thickness = if self.layout.show_rulers { RULER_PX } else { 0.0 };

        let viewport_rect = Rect::from_min_max(
            full_rect.min + Vec2::splat(ruler_thickness),
            full_rect.max,
        );

        let response = ui.allocate_rect(viewport_rect, Sense::click_and_drag());

        self.handle_wheel(ui, &response, viewport_rect);

        // Space + drag pans with any tool, without touching the image.
        let space = ui.input(|i| i.key_down(egui::Key::Space)) && !ui.ctx().wants_keyboard_input() && self.text_session.is_none();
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

        let resizing = self.handle_brush_resize(ui, &response);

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

        let pivot = viewport_rect.center() + self.pan;
        let turning = self.tool == ToolKind::RotateView && !pan_mode;
        if turning && response.drag_started_by(egui::PointerButton::Primary)
            && let Some(p) = ui.input(|i| i.pointer.press_origin())
        {
            self.view_turning = Some((self.view_angle, (p - pivot).angle()));
        }
        if turning && response.dragged_by(egui::PointerButton::Primary)
            && let (Some((from, grabbed)), Some(p)) = (self.view_turning, response.interact_pointer_pos())
        {
            let mut angle = from + (p - pivot).angle() - grabbed;
            if ui.input(|i| i.modifiers.shift) {
                let step = 15.0_f32.to_radians();
                angle = (angle / step).round() * step;
            }
            self.view_angle = egui::emath::normalized_angle(angle);
        }
        let turn = Turned::flipped(pivot, self.view_angle, self.view_flip);
        self.view_pivot = pivot;

        let display_size = Vec2::new(cw * self.zoom, ch * self.zoom);
        let canvas_rect = Rect::from_center_size(viewport_rect.center() + self.pan, display_size);

        self.canvas_rect = canvas_rect;
        #[cfg(test)]
        {
            self.ruler_origin = full_rect.min;
        }

        // Clip canvas drawing inside viewport (so rulers never get painted over)
        let clipped_painter = ui.painter().with_clip_rect(viewport_rect);

        // Transparency checkerboard
        draw_checkerboard(&clipped_painter, canvas_rect, 12.0, turn);

        // Pattern Preview repeats the picture around the canvas.
        if self.pattern_preview && self.view_angle == 0.0 && !self.view_flip && let Some(tex) = &self.canvas_texture {
            let whole = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
            let around = clipped_painter.clone();
            for (dx, dy) in [(-1.0, -1.0), (0.0, -1.0), (1.0, -1.0), (-1.0, 0.0), (1.0, 0.0), (-1.0, 1.0), (0.0, 1.0), (1.0, 1.0)] {
                around.image(tex.id(), canvas_rect.translate(canvas_rect.size() * Vec2::new(dx, dy)), whole, Color32::WHITE);
            }
        }

        if let Some(tex) = &self.canvas_texture {
            let mut mesh = egui::Mesh::with_texture(tex.id());
            let uv = [Pos2::ZERO, Pos2::new(1.0, 0.0), Pos2::new(1.0, 1.0), Pos2::new(0.0, 1.0)];
            for (pos, uv) in turn.corners(canvas_rect).into_iter().zip(uv) {
                mesh.vertices.push(egui::epaint::Vertex { pos, uv, color: Color32::WHITE });
            }
            mesh.indices = vec![0, 1, 2, 0, 2, 3];
            clipped_painter.add(mesh);
        }

        if self.show_compare(&response, &clipped_painter, canvas_rect, pan_mode) {
            return;
        }

        if self.show_warp(&response, &clipped_painter, canvas_rect, pan_mode) {
            return;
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
                turn.line(&clipped_painter, Pos2::new(x, canvas_rect.top()), Pos2::new(x, canvas_rect.bottom()), grid_stroke);
                x += screen_step;
            }
            let mut y = canvas_rect.top() + screen_step;
            while y < canvas_rect.bottom() - 0.5 {
                turn.line(&clipped_painter, Pos2::new(canvas_rect.left(), y), Pos2::new(canvas_rect.right(), y), grid_stroke);
                y += screen_step;
            }
        }

        self.draw_guides(&clipped_painter, canvas_rect, turn);

        turn.outline(&clipped_painter, canvas_rect.expand(0.5), Stroke::new(1.0_f32, Color32::from_gray(110)));

        let zoom = self.zoom;
        let to_canvas = |screen_pos: Pos2| -> Pos2 {
            let screen_pos = turn.off(screen_pos);
            Pos2::new(
                (screen_pos.x - canvas_rect.left()) / zoom,
                (screen_pos.y - canvas_rect.top()) / zoom,
            )
        };
        let to_screen = |canvas_pos: Pos2| -> Pos2 {
            canvas_rect.left_top() + canvas_pos.to_vec2() * zoom
        };

        // Handle Free Transform (Ctrl+T) dashed box & corner handles
        let guiding = !pan_mode && !resizing && !turning && self.handle_guide_drag(ui, &response, full_rect, canvas_rect, turn);
        if pan_mode || resizing || turning || guiding {
            // The drag belongs to the view or to the brush settings.
        } else if self.transform.is_some() {
            self.handle_free_transform(&response, &clipped_painter, &to_canvas, &to_screen);
        } else if self.tool == ToolKind::PerspectiveCrop {
            self.handle_perspective(&response, &clipped_painter, &to_canvas, &to_screen);
        } else if self.tool == ToolKind::Slice {
            self.handle_slice(&response, &clipped_painter, &to_canvas, &to_screen);
        } else if self.tool == ToolKind::Crop {
            self.handle_crop(&response, &clipped_painter, canvas_rect, (cw, ch));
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

        if self.tool == ToolKind::Pen {
            self.draw_path(&clipped_painter, canvas_rect, turn);
        }

        // Draw dashed layer bounds when Move tool has "Show Transform Controls" checked
        if self.transform.is_none()
            && self.tool == ToolKind::Move
            && self.show_transform_controls
            && let Some(layer) = self.engine.active.as_ref().and_then(|a| a.current_layer())
        {
            let (x0, y0, x1, y1) = layer.content_bounds();
            let br = Rect::from_min_max(to_screen(Pos2::new(x0, y0)), to_screen(Pos2::new(x1, y1)));
            let [a, b, c, d] = turn.corners(br);
            for (from, to) in [(a, b), (b, c), (c, d), (d, a)] {
                draw_dashed_line(&clipped_painter, from, to, 6.0, 4.0, Stroke::new(1.5_f32, Color32::from_rgb(56, 189, 248)));
            }
            let corners = [br.left_top(), br.right_top(), br.left_bottom(), br.right_bottom()];
            for c in corners {
                clipped_painter.rect_filled(Rect::from_center_size(turn.on(c), Vec2::splat(9.0)), 1.0, Color32::WHITE);
            }
            if let Some(p) = response.hover_pos().map(|p| turn.off(p)) {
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

        self.draw_selection(&clipped_painter, canvas_rect);

        if let Some((at, ..)) = self.brush_resize {
            self.draw_brush_resize(&clipped_painter, at);
        }

        // Brush cursor preview
        if self.brush_resize.is_none()
            && self.transform.is_none()
            && matches!(self.tool, ToolKind::Brush | ToolKind::Eraser)
            && let Some(hover) = response.hover_pos()
            && canvas_rect.contains(turn.off(hover))
        {
            let radius = (self.brush_size * 0.5 * self.zoom).max(2.0);
            clipped_painter.circle_stroke(
                hover,
                radius,
                Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 210)),
            );
        }

        // Photoshop Pixel Rulers (Ctrl+R)
        if self.layout.show_rulers && self.view_angle == 0.0 && !self.view_flip {
            draw_rulers(ui.painter(), full_rect, ruler_thickness, canvas_rect, self.zoom);
        }
    }

    fn sample_color(&mut self, screen: Pos2) {
        let view = Turned::flipped(self.view_pivot, self.view_angle, self.view_flip);
        let cp = (view.off(screen) - self.canvas_rect.min) / self.zoom;
        let Some(active) = self.engine.active.as_mut() else { return };
        let (w, h) = (active.meta.width as usize, active.meta.height as usize);
        if cp.x < 0.0 || cp.y < 0.0 || cp.x >= w as f32 || cp.y >= h as f32 {
            return;
        }
        let at = (cp.y as usize * w + cp.x as usize) * 4;
        if let Some(c) = active.composite().get(at..at + 3) {
            self.fg_color = [c[0], c[1], c[2], 255];
        }
    }

    /// Alt + right drag: sideways sets the brush size, up and down the
    /// hardness (down is harder). Returns `true` while the pointer must not paint.
    fn handle_brush_resize(&mut self, ui: &egui::Ui, response: &egui::Response) -> bool {
        let brush = self.transform.is_none() && matches!(self.tool, ToolKind::Brush | ToolKind::Eraser);
        let alt = ui.input(|i| i.modifiers.alt);
        // Alt with the left button picks up a color, as the Eyedropper would.
        if brush && alt && self.brush_resize.is_none() && ui.input(|i| i.pointer.primary_down()) {
            if let Some(p) = ui.input(|i| i.pointer.latest_pos()).filter(|p| response.rect.contains(*p)) {
                self.sample_color(p);
            }
            return true;
        }
        let button = |i: &egui::InputState| i.pointer.secondary_down();
        if brush && alt && !ui.input(|i| i.modifiers.shift) && response.drag_started() && ui.input(button)
            && let Some(at) = ui.input(|i| i.pointer.press_origin())
        {
            self.brush_resize = Some((at, self.brush_size, self.brush_hardness));
        }
        let Some((at, size, hardness)) = self.brush_resize else {
            return brush && alt;
        };
        if let Some(p) = ui.input(|i| i.pointer.latest_pos()) {
            let d = p - at;
            // Exponential: every 100 px doubles (right) or halves (left) the size.
            self.brush_size = (size * (d.x / 100.0).exp2()).round().clamp(1.0, 500.0);
            self.brush_hardness = (hardness + d.y / 200.0).clamp(0.05, 1.0);
        }
        if !ui.input(button) {
            self.brush_resize = None;
        }
        true
    }

    fn brush_hud_text(&self) -> String {
        format!("Size: {:.0} px\nHardness: {:.0}%\nOpacity: {:.0}%", self.brush_size, self.brush_hardness * 100.0, self.brush_opacity * 100.0)
    }

    /// A red disc at the start point that shows the size and how soft the edge is.
    fn draw_brush_resize(&self, painter: &egui::Painter, at: Pos2) {
        const STEPS: u32 = 64;
        let outer = self.brush_size * 0.5 * self.zoom;
        let inner = outer * self.brush_hardness;
        let solid = Color32::from_rgba_unmultiplied(230, 50, 50, 130);
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(at, solid);
        for i in 0..=STEPS {
            let a = i as f32 / STEPS as f32 * std::f32::consts::TAU;
            let dir = Vec2::angled(a);
            mesh.colored_vertex(at + dir * inner, solid);
            mesh.colored_vertex(at + dir * outer, Color32::TRANSPARENT);
        }
        for i in 0..STEPS {
            let (a, b) = (1 + i * 2, 3 + i * 2);
            mesh.add_triangle(0, a, b);
            mesh.add_triangle(a, a + 1, b);
            mesh.add_triangle(a + 1, b + 1, b);
        }
        painter.add(mesh);
        painter.circle_stroke(at, outer, Stroke::new(1.0_f32, Color32::WHITE));
        let label = self.brush_hud_text();
        let font = egui::FontId::proportional(13.0);
        let text = painter.layout_no_wrap(label, font, Color32::WHITE);
        let pos = at + Vec2::new(outer + 12.0, -text.size().y / 2.0);
        painter.rect_filled(Rect::from_min_size(pos, text.size()).expand(5.0), 3.0, Color32::from_black_alpha(200));
        painter.galley(pos, text, Color32::WHITE);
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
        let middle = box_rect.center();
        let view = Turned::flipped(self.view_pivot, self.view_angle, self.view_flip);
        let turn = egui::emath::Rot2::from_angle(tr.angle);
        let outline: Vec<Pos2> = [box_rect.left_top(), box_rect.right_top(), box_rect.right_bottom(), box_rect.left_bottom(), box_rect.left_top()]
            .map(|p| view.on(middle + turn * (p - middle)))
            .into();
        painter.extend(egui::Shape::dashed_line(&outline, Stroke::new(1.5_f32, Color32::from_rgb(56, 189, 248)), 6.0, 4.0));

        let corners = [
            (TransformHandle::TopLeft, box_rect.left_top()),
            (TransformHandle::TopRight, box_rect.right_top()),
            (TransformHandle::BottomLeft, box_rect.left_bottom()),
            (TransformHandle::BottomRight, box_rect.right_bottom()),
        ];

        for &(_, pos) in &corners {
            let hr = Rect::from_center_size(view.on(middle + turn * (pos - middle)), Vec2::splat(9.0));
            painter.rect_filled(hr, 1.0, Color32::WHITE);
            painter.rect_stroke(
                hr,
                1.0,
                Stroke::new(1.5_f32, Color32::from_rgb(14, 165, 233)),
                egui::StrokeKind::Inside,
            );
        }

        let mut command = None;
        let typed = tr.src.text.is_some();
        response.context_menu(|ui| {
            for (label, turn) in [("Rotate 180°", TransformCommand::Turn(180.0)), ("Rotate 90° Clockwise", TransformCommand::Turn(90.0)), ("Rotate 90° Counter Clockwise", TransformCommand::Turn(-90.0))] {
                if ui.button(label).clicked() {
                    command = Some(turn);
                    ui.close_menu();
                }
            }
            ui.separator();
            for (label, flip) in [("Flip Horizontal", TransformCommand::FlipHorizontal), ("Flip Vertical", TransformCommand::FlipVertical)] {
                if ui.add_enabled(!typed, egui::Button::new(label)).clicked() {
                    command = Some(flip);
                    ui.close_menu();
                }
            }
        });
        if let Some(command) = command {
            self.transform_command(command);
            return;
        }

        // Hit tests happen in the box's own unturned frame.
        let unturned = |p: Pos2| middle + egui::emath::Rot2::from_angle(-tr.angle) * (view.off(p) - middle);
        if let Some(p) = response.hover_pos().map(unturned) {
            if corners.iter().any(|c| p.distance(c.1) <= 10.0) || on_outline(box_rect, p) {
                response.ctx.set_cursor_icon(CursorIcon::PointingHand);
            } else if box_rect.contains(p) {
                response.ctx.set_cursor_icon(CursorIcon::Move);
            } else {
                response.ctx.set_cursor_icon(CursorIcon::Alias);
            }
        }

        let pointer = response.interact_pointer_pos();
        if response.drag_started_by(egui::PointerButton::Primary)
            && let Some(pos) = response.ctx.input(|i| i.pointer.press_origin()).or(pointer)
        {
            let raw = pos;
            let pos = unturned(pos);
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
            // A drag that starts outside the box turns it, as in Photoshop.
            let handle = hit.unwrap_or(TransformHandle::Rotate);
            tr.dragging = Some(handle);
            tr.drag_start_canvas = to_canvas(raw);
            tr.drag_start_dst = tr.dst_rect;
            tr.drag_start_angle = tr.angle;
        }
        if response.dragged_by(egui::PointerButton::Primary)
            && let (Some(handle), Some(pos)) = (tr.dragging, pointer)
        {
            let cur = to_canvas(pos);
            let dx = cur.x - tr.drag_start_canvas.x;
            let dy = cur.y - tr.drag_start_canvas.y;
            let (ox0, oy0, ox1, oy1) = tr.drag_start_dst;

            let (mx, my) = ((ox0 + ox1) * 0.5, (oy0 + oy1) * 0.5);
            let spin = egui::emath::Rot2::from_angle(tr.angle);
            tr.dst_rect = if handle == TransformHandle::Rotate {
                let from = (tr.drag_start_canvas - Pos2::new(mx, my)).angle();
                let mut angle = tr.drag_start_angle + (cur - Pos2::new(mx, my)).angle() - from;
                if shift {
                    let step = 15.0_f32.to_radians();
                    angle = (angle / step).round() * step;
                }
                tr.angle = angle;
                tr.drag_start_dst
            } else if handle == TransformHandle::Move {
                let (mut dx, mut dy) = (dx, dy);
                if snap && tr.angle == 0.0 {
                    dx += snap_delta(ox0 + dx, ox1 + dx, cw, reach);
                    dy += snap_delta(oy0 + dy, oy1 + dy, ch, reach);
                }
                (ox0 + dx, oy0 + dy, ox1 + dx, oy1 + dy)
            } else {
                let local = egui::emath::Rot2::from_angle(-tr.angle) * Vec2::new(dx, dy);
                let snapping = (snap && tr.angle == 0.0).then_some((cw, ch, reach));
                let (x0, y0, x1, y1) = resize_rect(tr.drag_start_dst, handle, (local.x, local.y), !shift, snapping);
                // Move the result so that the opposite corner stays where it is on screen.
                let off = Vec2::new((x0 + x1) * 0.5 - mx, (y0 + y1) * 0.5 - my);
                let fix = spin * off - off;
                (x0 + fix.x, y0 + fix.y, x1 + fix.x, y1 + fix.y)
            };

            if let Some(active) = self.engine.active.as_mut()
                && let Some(layer) = active.layers.get_mut(tr.layer_idx)
            {
                let (cw, ch) = (active.meta.width, active.meta.height);
                layer.transform_rotated(&tr.src, tr.src_rect, tr.dst_rect, tr.angle, cw, ch);
                active.composite_dirty = true;
                self.force_full_upload = true;
            }
        }
        if response.drag_stopped() {
            tr.dragging = None;
        }
    }

    /// An entry of the right-click menu of Free Transform.
    fn transform_command(&mut self, command: TransformCommand) {
        let Some(tr) = self.transform.as_mut() else { return };
        let (x0, y0, x1, y1) = tr.src_rect;
        match command {
            TransformCommand::Turn(degrees) => tr.angle += degrees.to_radians(),
            TransformCommand::FlipHorizontal => {
                tr.src.flip_horizontal();
                tr.src.x = (x0 + x1).round() as i32 - tr.src.x - tr.src.width as i32;
                tr.flipped = !tr.flipped;
            }
            TransformCommand::FlipVertical => {
                tr.src.flip_vertical();
                tr.src.y = (y0 + y1).round() as i32 - tr.src.y - tr.src.height as i32;
                tr.flipped = !tr.flipped;
            }
        }
        if let Some(active) = self.engine.active.as_mut()
            && let Some(layer) = active.layers.get_mut(tr.layer_idx)
        {
            let (cw, ch) = (active.meta.width, active.meta.height);
            layer.transform_rotated(&tr.src, tr.src_rect, tr.dst_rect, tr.angle, cw, ch);
            active.composite_dirty = true;
            self.force_full_upload = true;
        }
    }

    /// Starts a brush or eraser stroke with a dab at `at`, in canvas pixels.
    fn paint_dab(&mut self, at: Pos2, cw: f32, ch: f32) {
        let erase = self.tool == ToolKind::Eraser;
        let brush = crate::brush::Brush {
            radius: self.brush_size * 0.5,
            hardness: self.brush_hardness,
            opacity: self.brush_opacity,
            flow: self.brush_flow,
            smoothing: self.brush_smoothing,
            square: self.brush_square,
            color: self.fg_color,
            erase,
        };
        self.engine.push_undo_snapshot(if erase { "Eraser" } else { "Brush Tool" });
        let Some(active) = self.engine.active.as_mut() else { return };
        let Some(layer) = active.current_layer_mut() else { return };
        let (stroke, dirty) = crate::brush::Stroke::begin(layer, brush, at - Vec2::new(layer.x as f32, layer.y as f32));
        self.brush_stroke = Some(stroke);
        if let Some(r) = dirty.and_then(|d| layer.to_canvas_rect(d, cw as u32, ch as u32)) {
            active.clip_to_selection(Some(r));
            active.mark_dirty_rect(r);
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

        if self.tool == ToolKind::Move && self.auto_select && begins && !response.ctx.input(|i| i.modifiers.alt)
            && self.engine.active.as_ref().is_some_and(|a| a.selection.is_none())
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
        if self.picking_white_balance {
            if (response.clicked_by(egui::PointerButton::Primary) || response.drag_stopped())
                && let Some(pos) = pointer_pos
            {
                self.pick_white_balance(to_canvas(pos));
            }
            return;
        }
        let edits = !(matches!(self.tool, ToolKind::Hand | ToolKind::RotateView | ToolKind::Zoom | ToolKind::Eyedropper) || self.tool.is_selector());
        // Alt+drag with the Move tool copies the layer, which leaves a locked one untouched.
        let copying = self.tool == ToolKind::Move && alt_down;
        let stays = matches!(self.tool, ToolKind::Move);
        let blocked = self.engine.active.as_ref().and_then(|a| a.current_layer()).is_some_and(|l| if stays { l.locked } else { l.pixels_locked() || (l.text.is_some() && self.tool != ToolKind::Type) });
        let masking = self.mask_target() && matches!(self.tool, ToolKind::Brush | ToolKind::Eraser | ToolKind::Gradient);
        let blocked = blocked && !masking;
        if edits && !copying && blocked {
            if begins {
                let message = if self.engine.active.as_ref().and_then(|a| a.current_layer()).is_some_and(|l| l.locked) { "The layer is locked" } else { "Rasterize the type layer first (Layer > Rasterize Type)" };
                self.set_status(message, true);
            }
            return;
        }

        match self.tool {
            ToolKind::Move => {
                if response.drag_started_by(egui::PointerButton::Primary)
                    && let Some(pos) = pointer_pos
                {
                    // Type moves as a whole layer; a selection cannot cut pieces out of it.
                    let selection = self.engine.active.as_ref().filter(|a| a.current_layer().is_none_or(|l| l.text.is_none())).and_then(|a| a.selection.clone());
                    self.moving_selection = selection.clone().map(|s| (s, alt_down));
                    if selection.is_some() {
                        // Only the selected pixels move, within the same layer.
                        self.engine.push_move_snapshot("Move");
                    } else if alt_down {
                        // Alt + Left-click + Drag duplicates the active layer!
                        if self.engine.duplicate_active_layer().is_ok() {
                            self.force_full_upload = true;
                            self.set_status("Duplicated layer (Alt+Drag)", false);
                        }
                    }
                    if selection.is_none() && !alt_down {
                        self.engine.push_undo_snapshot("Move");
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
                    if self.layout.snap && self.moving_selection.is_none() {
                        let reach = SNAP_PX / self.zoom;
                        dx += guide_snap(x0 + dx, x1 + dx, &self.guide_positions(true), reach)
                            .unwrap_or_else(|| snap_delta(x0 + dx, x1 + dx, cw, reach));
                        dy += guide_snap(y0 + dy, y1 + dy, &self.guide_positions(false), reach)
                            .unwrap_or_else(|| snap_delta(y0 + dy, y1 + dy, ch, reach));
                    }
                    let (dx, dy) = (dx.round() as i32, dy.round() as i32);
                    if let Some(active) = self.engine.active.as_mut()
                        && let Some(layer) = active.layers.get_mut(layer_idx)
                    {
                        let (cw, ch) = (active.meta.width, active.meta.height);
                        *layer = src.clone();
                        if let Some((sel, copy)) = self.moving_selection.clone() {
                            layer.move_selected(&sel, (dx, dy), copy);
                            active.selection = Some(sel.translated(dx, dy));
                        } else {
                            layer.translate(dx, dy, cw, ch);
                        }
                        active.mark_dirty();
                        self.force_full_upload = true;
                    }
                    // Smart guides: a line wherever the moved box now lines up with the canvas.
                    if self.layout.snap && self.moving_selection.is_none() {
                        let pink = Stroke::new(1.0_f32, Color32::from_rgb(255, 0, 200));
                        let (dx, dy) = (dx as f32, dy as f32);
                        for x in guide_lines(x0 + dx, x1 + dx, cw) {
                            let x = canvas_rect.min.x + x * self.zoom;
                            Turned::flipped(self.view_pivot, self.view_angle, self.view_flip).line(painter, Pos2::new(x, canvas_rect.top()), Pos2::new(x, canvas_rect.bottom()), pink);
                        }
                        for y in guide_lines(y0 + dy, y1 + dy, ch) {
                            let y = canvas_rect.min.y + y * self.zoom;
                            Turned::flipped(self.view_pivot, self.view_angle, self.view_flip).line(painter, Pos2::new(canvas_rect.left(), y), Pos2::new(canvas_rect.right(), y), pink);
                        }
                    }
                }
                if response.drag_stopped() {
                    self.move_dragging = None;
                    self.moving_selection = None;
                }
            }
            ToolKind::Brush | ToolKind::Eraser if masking => {
                let at = pointer_pos.map(&to_canvas);
                self.paint_mask_input(response, at);
            }
            ToolKind::Brush | ToolKind::Eraser => {
                let primary = egui::PointerButton::Primary;
                let started = response.drag_started_by(primary);
                if (started || response.clicked_by(primary))
                    && let Some(pos) = pointer_pos
                {
                    let origin = if started { response.ctx.input(|i| i.pointer.press_origin()) } else { None };
                    let cp = to_canvas(origin.unwrap_or(pos));
                    if cp.x >= 0.0 && cp.y >= 0.0 && cp.x < cw && cp.y < ch {
                        self.paint_dab(cp, cw, ch);
                    }
                } else if response.dragged_by(primary)
                    && let Some(pos) = pointer_pos
                    && let Some(stroke) = self.brush_stroke.as_mut()
                    && let Some(active) = self.engine.active.as_mut()
                    && let Some(layer) = active.current_layer_mut()
                {
                    let cp = to_canvas(pos) - Vec2::new(layer.x as f32, layer.y as f32);
                    if let Some(rect) = stroke.extend(layer, cp)
                        && let Some(r) = layer.to_canvas_rect(rect, cw as u32, ch as u32)
                    {
                        active.clip_to_selection(Some(r));
                        active.mark_dirty_rect(r);
                    }
                }
                if response.drag_stopped() || response.clicked_by(primary) {
                    self.brush_stroke = None;
                }
            }
            ToolKind::Fill => {
                if response.clicked_by(egui::PointerButton::Primary)
                    && let Some(pos) = pointer_pos
                {
                    let cp = to_canvas(pos);
                    if cp.x >= 0.0 && cp.y >= 0.0 && cp.x < cw && cp.y < ch {
                        self.engine.push_undo_snapshot("Paint Bucket");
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
                                active.clip_to_selection(None);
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
                    let view = Turned::flipped(self.view_pivot, self.view_angle, self.view_flip);
                    let pen = Stroke::new(2.0_f32, preview_color);
                    if self.tool == ToolKind::Rect {
                        view.outline(painter, sr, pen);
                    } else {
                        let points = (0..96)
                            .map(|i| view.on(sr.center() + Vec2::angled(i as f32 / 96.0 * std::f32::consts::TAU) * sr.size() * 0.5))
                            .collect();
                        painter.add(egui::Shape::closed_line(points, pen));
                    }
                }
                if response.drag_stopped()
                    && let (Some(s), Some(e)) = (self.shape_start.take(), self.shape_current.take())
                {
                    let drawn = self.engine.draw_shape(
                        self.tool == ToolKind::Ellipse,
                        (s.x as i32, s.y as i32),
                        (e.x as i32, e.y as i32),
                        self.fg_color,
                        self.shape_filled,
                        self.brush_size.max(1.0) as u32,
                    );
                    match drawn {
                        Ok(()) => self.force_full_upload = true,
                        Err(error) => self.set_status(error.to_string(), true),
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
            ToolKind::Hand | ToolKind::RotateView | ToolKind::Crop | ToolKind::PerspectiveCrop | ToolKind::Slice => {}
            ToolKind::MarqueeRect | ToolKind::MarqueeEllipse | ToolKind::MarqueeRow | ToolKind::MarqueeColumn => {
                self.handle_marquee(response, cw, ch, to_canvas);
            }
            ToolKind::Lasso | ToolKind::PolygonLasso | ToolKind::MagicWand | ToolKind::QuickSelect | ToolKind::ObjectSelect => self.handle_lasso(response, to_canvas),
            ToolKind::CloneStamp | ToolKind::Healing | ToolKind::Remove => self.handle_retouch(response, painter, canvas_rect, to_canvas),
            ToolKind::Type => self.handle_type(response, painter, canvas_rect, to_canvas),
            ToolKind::Pen => self.handle_pen(response, to_canvas),
            ToolKind::Gradient => self.handle_gradient(response, painter, canvas_rect, pointer_pos.map(&to_canvas)),
            ToolKind::Dodge | ToolKind::Burn | ToolKind::Sponge | ToolKind::Blur | ToolKind::Sharpen | ToolKind::Smudge => self.handle_toning(response, pointer_pos.map(&to_canvas)),
        }
    }

    fn thumbnail(&mut self, ctx: &egui::Context, idx: usize) -> Option<egui::TextureId> {
        let active = self.engine.active.as_ref()?;
        let layer = active.layers.get(idx)?;
        if !self.thumbs_stale && let Some(t) = self.thumbs.get(&layer.id) {
            return Some(t.id());
        }
        // Entire Document shows the layer where it sits; Layer Bounds shows just the layer.
        let bounds = self.layout.thumbnail_layer_bounds && !layer.is_empty_kind() && layer.width > 0 && layer.height > 0;
        let (ox, oy, cw, ch) = if bounds {
            (layer.x, layer.y, layer.width as f32, layer.height as f32)
        } else {
            (0, 0, active.meta.width as f32, active.meta.height as f32)
        };
        let k = self.layout.thumbnail_size.clamp(16, 64) as f32 / cw.max(ch);
        let (w, h) = (((cw * k) as usize).max(1), ((ch * k) as usize).max(1));
        let mut image = ColorImage::new([w, h], Color32::from_gray(200));
        for y in 0..h {
            for x in 0..w {
                let lx = (x as f32 / w as f32 * cw) as i32 + ox - layer.x;
                let ly = (y as f32 / h as f32 * ch) as i32 + oy - layer.y;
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

    fn preset_rows(&mut self, ui: &mut egui::Ui) {
        ui.strong("Presets");
        ui.horizontal_wrapped(|ui| {
            for name in self.engine.adjustment_presets().into_keys() {
                let button = ui.button(&name).on_hover_text("Right-click to delete");
                button.context_menu(|ui| {
                    if ui.button("Delete Preset").clicked() {
                        let deleted = self.engine.delete_adjustment_preset(&name).map(|_| ());
                        self.report(deleted);
                        ui.close_menu();
                    }
                });
                if button.clicked() {
                    let applied = self.engine.apply_adjustment_preset(&name).map(|_| ());
                    self.force_full_upload = true;
                    self.report(applied);
                }
            }
            if ui.button("Save Preset").on_hover_text("Keep the adjustment layers as a preset").clicked() {
                match self.engine.save_adjustment_preset(None) {
                    Ok(Some(name)) => self.set_status(format!("Saved {name}"), false),
                    Ok(None) => self.set_status("Add an adjustment layer first", true),
                    Err(e) => self.set_status(e.to_string(), true),
                }
            }
        });
        ui.separator();
    }

    /// Shift+Alt+right-click with a painting tool opens a colour picker there.
    fn hud_color_picker(&mut self, ctx: &egui::Context) {
        let (open, at) = ctx.input(|i| {
            let asked = i.modifiers.alt && i.modifiers.shift && i.pointer.secondary_pressed();
            (asked && matches!(self.tool, ToolKind::Brush | ToolKind::Fill), i.pointer.latest_pos())
        });
        if open && self.screen == Screen::Editor {
            self.hud_picker = at;
        }
        let Some(pos) = self.hud_picker else { return };
        let mut color = Color32::from_rgb(self.fg_color[0], self.fg_color[1], self.fg_color[2]);
        egui::Area::new(egui::Id::new("hud_picker")).fixed_pos(pos).order(egui::Order::Foreground).constrain(true).show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.spacing_mut().slider_width = 180.0;
                egui::color_picker::color_picker_color32(ui, &mut color, egui::color_picker::Alpha::Opaque);
                if ui.button("Done").clicked() {
                    self.hud_picker = None;
                }
            });
        });
        self.fg_color = [color.r(), color.g(), color.b(), 255];
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.hud_picker = None;
        }
    }

    fn render_adjustments_tab(&mut self, ui: &mut egui::Ui) {
        self.preset_rows(ui);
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
                        Color32::from_gray(75)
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
                            RichText::new(format!("{} px x {} px (RGB/8)", a.meta.width, a.meta.height))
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
                    .pivot(egui::Align2::CENTER_CENTER)
                    .default_pos(ctx.screen_rect().center())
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
                    .pivot(egui::Align2::CENTER_CENTER)
                    .default_pos(ctx.screen_rect().center())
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
                    .pivot(egui::Align2::CENTER_CENTER)
                    .default_pos(ctx.screen_rect().center())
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
                    .pivot(egui::Align2::CENTER_CENTER)
                    .default_pos(ctx.screen_rect().center())
                    .show(ctx, |ui| {
                        ui.label(format!(
                            "Move \"{name}\" to Deleted? You can restore it from there."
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
                                match self.engine.projects.trash_project(&id) {
                                    Ok(()) => {
                                        self.refresh_projects();
                                        self.set_status(format!("Moved \"{name}\" to Deleted"), false);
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
                    .pivot(egui::Align2::CENTER_CENTER)
                    .default_pos(ctx.screen_rect().center())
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
        self.apply_keymap(ctx);
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.close_style_editor(false);
            if matches!(self.dialog, Dialog::None) {
                self.dialog = Dialog::ConfirmCloseApp;
            }
        }

        // Keep GUI zoom strictly locked at 1.0 (Ctrl+/- only zooms the canvas image!)
        if (ctx.zoom_factor() - 1.0).abs() > 0.001 {
            ctx.set_zoom_factor(1.0);
        }

        self.poll_file_dialog(ctx);
        self.poll_fill(ctx);
        // Space would otherwise "click" whichever button was used last.
        if !ctx.wants_keyboard_input()
            && ctx.input(|i| i.key_down(egui::Key::Space))
            && let Some(id) = ctx.memory(|m| m.focused())
        {
            ctx.memory_mut(|m| m.surrender_focus(id));
        }
        // While a filter is previewed, only its dialog takes input.
        if !ctx.input(|i| i.pointer.any_down()) {
            self.type_undo_taken = false;
        }
        self.type_keys(ctx);
        let filtering = self.filter_dialog.is_some() || self.amount_dialog.is_some() || self.fade_dialog.is_some() || self.fill_dialog.is_some() || self.guide_dialog.is_some() || self.search.is_some() || self.color_picker.is_some()  || self.preferences.is_some();
        if !filtering {
            self.handle_dropped_files(ctx);
            if self.text_session.is_none() {
                self.handle_clipboard_keys(ctx);
            }
        }
        if self.style_editor.is_none() && !filtering {
            self.handle_shortcuts(ctx);
        }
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

        self.render_style_editor(ctx);
        self.render_filter_dialog(ctx);
        self.render_fade_dialog(ctx);
        self.render_fill_dialog(ctx);
        self.render_amount_dialog(ctx);
        self.render_processor(ctx);
        self.render_actions(ctx);
        self.render_keymap(ctx);
        self.render_liquify(ctx);
        self.render_camera_raw(ctx);
        self.render_refine(ctx);
        self.compare_bar(ctx);
        self.render_guide_dialog(ctx);
        self.gradient_editor(ctx);
        self.hud_color_picker(ctx);
        self.render_search(ctx);
        self.render_color_picker(ctx);
        self.render_preferences(ctx);
        self.render_size_dialog(ctx);
        self.render_export_dialog(ctx);
        self.render_timelapse(ctx);
        self.render_dialogs(ctx);
        // Tab toggled the panels, so it must not also move keyboard focus.
        if std::mem::take(&mut self.tab_used) {
            ctx.memory_mut(|m| {
                if let Some(id) = m.focused() {
                    m.surrender_focus(id);
                }
            });
        }
    }
}

fn percent_slider(value: &mut f32) -> egui::Slider<'_> {
    egui::Slider::new(value, 0.05..=1.0)
        .custom_formatter(|v, _| format!("{:.0}%", v * 100.0))
        .custom_parser(|s| s.trim().trim_end_matches('%').parse::<f64>().ok().map(|v| v / 100.0))
}

fn apply_photoshop_theme(ctx: &egui::Context, dark: bool) {
    let mut visuals = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    visuals.interact_cursor = None;
    if dark {
        let gray = Color32::from_gray;
        visuals.panel_fill = gray(83);
        visuals.window_fill = gray(83);
        visuals.faint_bg_color = gray(77);
        visuals.extreme_bg_color = gray(69);
        visuals.selection.bg_fill = gray(107);
        visuals.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);
        visuals.window_stroke = Stroke::new(1.0_f32, gray(48));
        let w = &mut visuals.widgets;
        w.noninteractive.bg_fill = gray(83);
        w.noninteractive.bg_stroke = Stroke::new(1.0_f32, gray(66));
        w.noninteractive.fg_stroke.color = gray(221);
        for (state, fill) in [(&mut w.inactive, 69), (&mut w.hovered, 100), (&mut w.active, 110), (&mut w.open, 100)] {
            state.bg_fill = gray(fill);
            state.weak_bg_fill = gray(fill);
            state.bg_stroke = Stroke::new(1.0_f32, gray(102));
            state.fg_stroke.color = gray(230);
        }
    }
    ctx.set_visuals(visuals);
}

/// Source Sans 3 (SIL OFL, see assets/fonts) is the closest open match for the reference
/// font; egui's own fonts remain the fallback.
fn load_ui_font(ctx: &egui::Context) {
    let bytes = include_bytes!("../assets/fonts/SourceSans3-Regular.ttf");
    // Source Sans draws small for its size, so it is scaled to match the reference text.
    let tweak = egui::FontTweak { scale: 1.08, ..Default::default() };
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert("source-sans".into(), egui::FontData::from_static(bytes).tweak(tweak).into());
    fonts.families.entry(egui::FontFamily::Proportional).or_default().insert(0, "source-sans".into());
    ctx.set_fonts(fonts);
}

fn draw_tool_button_bg(ui: &egui::Ui, rect: Rect, active: bool, hovered: bool) {
    let fill = if active {
        Color32::from_gray(48)
    } else if hovered {
        ui.visuals().widgets.hovered.bg_fill
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, 5.0, fill);
}

#[derive(Clone, Copy)]
enum RailItem {
    Tool(ToolKind, &'static str),
    Shapes,
    Marquee,
    /// A tool from the reference screens that is not built yet.
    Later(Glyph, &'static str),
    /// Tools behind one button.
    Group(&'static [ToolKind]),
}

#[derive(Clone, Copy)]
enum Glyph {
    Healing,
    Stamp,
    Pen,
    Type,
    PathSelect,
    More,
}

/// A greyed-out rail button.
/// History is a clock, Properties sliders, Adjustments a half-filled circle, Character a letter.
fn strip_icon(p: &egui::Painter, c: Pos2, panel: workspace::Panel, color: Color32) {
    use workspace::Panel;
    let pen = Stroke::new(1.5_f32, color);
    let at = |x: f32, y: f32| c + Vec2::new(x, y);
    match panel {
        Panel::History => {
            p.circle_stroke(c, 8.0, pen);
            p.line_segment([c, at(0.0, -5.0)], pen);
            p.line_segment([c, at(4.0, 2.0)], pen);
        }
        Panel::Properties => {
            for (y, knob) in [(-6.0, 3.0), (0.0, -4.0), (6.0, 1.0)] {
                p.line_segment([at(-9.0, y), at(9.0, y)], pen);
                p.circle_filled(at(knob, y), 2.8, color);
            }
        }
        Panel::Adjustments => {
            p.circle_stroke(c, 8.0, pen);
            let half = (0..=16).map(|i| c + Vec2::angled(std::f32::consts::FRAC_PI_2 + i as f32 / 16.0 * std::f32::consts::PI) * 8.0).collect();
            p.add(egui::Shape::convex_polygon(half, color, Stroke::NONE));
        }
        _ => {
            p.text(c, egui::Align2::CENTER_CENTER, "A|", egui::FontId::proportional(16.0), color);
        }
    }
}

fn later_button(ui: &mut egui::Ui, size: Vec2, glyph: Glyph, name: &str) {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    resp.on_hover_text(format!("{name}: not available yet"));
    draw_glyph(ui.painter(), rect.center(), glyph, Color32::from_gray(140));
}

fn draw_glyph(p: &egui::Painter, c: Pos2, glyph: Glyph, col: Color32) {
    let pen = Stroke::new(1.5_f32, col);
    let line = |points: &[(f32, f32)]| {
        p.add(egui::Shape::line(points.iter().map(|&(x, y)| c + Vec2::new(x, y)).collect(), pen));
    };
    let dot = |x: f32, y: f32, r: f32| {
        p.circle_filled(c + Vec2::new(x, y), r, col);
    };
    match glyph {
        Glyph::Healing => {
            line(&[(-8.0, 3.0), (3.0, -8.0), (8.0, -3.0), (-3.0, 8.0), (-8.0, 3.0)]);
            dot(0.0, 0.0, 1.5);
        }
        Glyph::Stamp => {
            line(&[(-8.0, 5.0), (-8.0, 1.0), (-2.0, 1.0), (-3.0, -5.0), (0.0, -8.0), (3.0, -5.0), (2.0, 1.0), (8.0, 1.0), (8.0, 5.0), (-8.0, 5.0)]);
            line(&[(-8.0, 8.0), (8.0, 8.0)]);
        }
        Glyph::Pen => {
            line(&[(-8.0, 8.0), (-5.0, -3.0), (2.0, -8.0), (8.0, -2.0), (3.0, 5.0), (-8.0, 8.0), (0.0, 0.0)]);
            dot(1.0, -1.0, 1.8);
        }
        Glyph::Type => {
            line(&[(-7.0, -5.0), (-7.0, -8.0), (7.0, -8.0), (7.0, -5.0)]);
            line(&[(0.0, -8.0), (0.0, 8.0)]);
            line(&[(-3.0, 8.0), (3.0, 8.0)]);
        }
        Glyph::PathSelect => line(&[(-4.0, -9.0), (-4.0, 7.0), (0.0, 3.0), (3.0, 9.0), (5.0, 8.0), (2.0, 2.0), (7.0, 2.0), (-4.0, -9.0)]),
        Glyph::More => {
            for x in [-6.0, 0.0, 6.0] {
                dot(x, 0.0, 1.7);
            }
        }
    }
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
        ToolKind::Gradient => {
            let r = Rect::from_center_size(c, Vec2::new(15.0, 12.0));
            for i in 0..5 {
                let strip = Rect::from_min_size(r.min + Vec2::new(i as f32 * 3.0, 0.0), Vec2::new(3.0, 12.0));
                painter.rect_filled(strip, 0.0, col.gamma_multiply(0.2 + 0.2 * i as f32));
            }
        }
        ToolKind::Dodge => {
            painter.circle_filled(c + Vec2::new(-2.0, -2.0), 5.0, col);
            painter.line_segment([c + Vec2::new(1.0, 1.0), c + Vec2::new(8.0, 8.0)], s);
        }
        ToolKind::Burn => {
            painter.circle_stroke(c + Vec2::new(-2.0, -2.0), 5.0, s);
            painter.line_segment([c + Vec2::new(1.0, 1.0), c + Vec2::new(8.0, 8.0)], s);
        }
        ToolKind::Blur => {
            painter.circle_filled(c + Vec2::new(0.0, 2.0), 5.0, col);
            painter.line_segment([c + Vec2::new(-4.0, 0.0), c + Vec2::new(0.0, -8.0)], s);
            painter.line_segment([c + Vec2::new(4.0, 0.0), c + Vec2::new(0.0, -8.0)], s);
        }
        ToolKind::Sharpen => {
            let tip = [c + Vec2::new(0.0, -8.0), c + Vec2::new(6.0, 7.0), c + Vec2::new(-6.0, 7.0), c + Vec2::new(0.0, -8.0)];
            painter.add(egui::Shape::line(tip.to_vec(), s));
        }
        ToolKind::Smudge => {
            painter.line_segment([c + Vec2::new(-6.0, 7.0), c + Vec2::new(3.0, -4.0)], Stroke::new(4.0_f32, col));
            painter.circle_filled(c + Vec2::new(5.0, -6.0), 2.5, col);
        }
        ToolKind::Sponge => {
            painter.rect_stroke(Rect::from_center_size(c, Vec2::new(15.0, 10.0)), 4.0, s, egui::StrokeKind::Middle);
            painter.circle_filled(c, 2.0, col);
        }
        ToolKind::Eyedropper => {
            painter.line_segment([c + Vec2::new(-7.0, 7.0), c + Vec2::new(5.0, -5.0)], s);
            painter.circle_filled(c + Vec2::new(6.0, -6.0), 3.0, col);
        }
        ToolKind::RotateView => {
            let arc: Vec<Pos2> = (0..=18).map(|i| c + Vec2::angled(i as f32 * 0.28) * 7.0).collect();
            let end = arc[0];
            painter.add(egui::Shape::line(arc, s));
            painter.line_segment([end, end + Vec2::new(3.0, -3.0)], s);
            painter.line_segment([end, end + Vec2::new(-3.0, -3.0)], s);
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
        ToolKind::MarqueeRect | ToolKind::MarqueeEllipse | ToolKind::MarqueeRow | ToolKind::MarqueeColumn => {
            select_crop::draw_marquee_icon(painter, c, tool, col);
        }
        ToolKind::Lasso | ToolKind::PolygonLasso => {
            let points: &[(f32, f32)] = if tool == ToolKind::Lasso {
                &[(-5.0, 8.0), (-3.0, 3.0), (-8.0, -3.0), (-1.0, -7.0), (8.0, -5.0), (5.0, 2.0), (-3.0, 3.0)]
            } else {
                &[(-6.0, 8.0), (-3.0, 3.0), (-8.0, -5.0), (2.0, -8.0), (8.0, 0.0), (-3.0, 3.0)]
            };
            painter.add(egui::Shape::line(points.iter().map(|&(x, y)| c + Vec2::new(x, y)).collect(), s));
        }
        ToolKind::MagicWand | ToolKind::QuickSelect | ToolKind::ObjectSelect => {
            if tool == ToolKind::ObjectSelect {
                painter.rect_stroke(egui::Rect::from_center_size(c, Vec2::splat(17.0)), 0.0, s, egui::StrokeKind::Middle);
            } else if tool == ToolKind::QuickSelect {
                painter.circle_stroke(c + Vec2::new(3.0, -3.0), 6.0, s);
            }
            painter.line_segment([c + Vec2::new(-7.0, 7.0), c + Vec2::new(2.0, -2.0)], s);
            for (x, y) in [(5.0, -8.0), (8.0, -2.0), (-1.0, -8.0), (8.0, -8.0), (5.0, -5.0)] {
                painter.circle_filled(c + Vec2::new(x, y), 1.2, col);
            }
        }
        ToolKind::Slice => {
            painter.line_segment([c + Vec2::new(-8.0, 8.0), c + Vec2::new(8.0, -8.0)], s);
            painter.line_segment([c + Vec2::new(-8.0, 8.0), c + Vec2::new(0.0, 7.0)], s);
        }
        ToolKind::Crop | ToolKind::PerspectiveCrop => {
            if tool == ToolKind::PerspectiveCrop {
                painter.line_segment([c + Vec2::new(-9.0, 9.0), c + Vec2::new(9.0, -9.0)], s);
            }
            for pts in [[(-5.0, -9.0), (-5.0, 5.0), (9.0, 5.0)], [(-9.0, -5.0), (5.0, -5.0), (5.0, 9.0)]] {
                painter.add(egui::Shape::line(pts.map(|(x, y)| c + Vec2::new(x, y)).to_vec(), s));
            }
        }
        ToolKind::Remove => draw_glyph(painter, c, Glyph::Healing, col),
        ToolKind::CloneStamp => draw_glyph(painter, c, Glyph::Stamp, col),
        ToolKind::Healing => draw_glyph(painter, c, Glyph::Healing, col),
        ToolKind::Type => draw_glyph(painter, c, Glyph::Type, col),
        ToolKind::Pen => draw_glyph(painter, c, Glyph::Pen, col),
        ToolKind::Zoom => {
            painter.circle_stroke(c + Vec2::new(-2.0, -2.0), 5.5, s);
            painter.line_segment(
                [c + Vec2::new(2.0, 2.0), c + Vec2::new(7.5, 7.5)],
                Stroke::new(2.2_f32, col),
            );
        }
    }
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

fn draw_checkerboard(painter: &egui::Painter, rect: Rect, tile: f32, turn: Turned) {
    let light = Color32::from_gray(205);
    let dark = Color32::from_gray(165);
    turn.fill(painter, rect, light);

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
                turn.fill(painter, Rect::from_min_max(min, max), dark);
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

fn run_folder_dialog() -> Option<PathBuf> {
    let start = dirs::picture_dir().or_else(dirs::home_dir).unwrap_or_else(|| PathBuf::from("."));
    let picked = Command::new("kdialog")
        .arg("--getexistingdirectory")
        .arg(&start)
        .output()
        .or_else(|_| Command::new("zenity").args(["--file-selection", "--directory"]).output())
        .ok()
        .filter(|out| out.status.success())?;
    let path = String::from_utf8_lossy(&picked.stdout).trim().to_string();
    (!path.is_empty()).then(|| PathBuf::from(path))
}

fn run_lut_dialog() -> Option<PathBuf> {
    let start = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
    let picked = Command::new("kdialog")
        .arg("--getopenfilename")
        .arg(&start)
        .arg("3D LUT (*.cube)")
        .output()
        .or_else(|_| Command::new("zenity").args(["--file-selection", "--file-filter=3D LUT | *.cube"]).output())
        .ok()
        .filter(|out| out.status.success())?;
    let path = String::from_utf8_lossy(&picked.stdout).trim().to_string();
    (!path.is_empty()).then(|| PathBuf::from(path))
}

fn run_open_dialog() -> Option<PathBuf> {
    let start_dir = dirs::picture_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."));

    if let Ok(out) = Command::new("kdialog")
        .arg("--getopenfilename")
        .arg(&start_dir)
        .arg("Images (*.png *.jpg *.jpeg *.webp *.tif *.tiff *.bmp *.gif *.psd)")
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
        .arg("--file-filter=Images | *.png *.jpg *.jpeg *.webp *.tif *.tiff *.bmp *.gif *.psd")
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

fn run_save_dialog(start_path: &PathBuf, title: &str) -> Option<PathBuf> {
    if let Ok(out) = Command::new("kdialog")
        .arg("--getsavefilename")
        .arg(start_path)
        .arg(if start_path.extension().is_some_and(|x| x == "pdf") { "PDF Document (*.pdf)" } else if start_path.extension().is_some_and(|x| x == "mp4") { "MP4 Video (*.mp4)" } else { "Photoshop (*.psd);;PNG Image (*.png);;JPEG Image (*.jpg *.jpeg);;WebP Image (*.webp);;TIFF Image (*.tif *.tiff);;BMP Image (*.bmp);;GIF Image (*.gif)" })
        .arg("--title")
        .arg(title)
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
        .arg(format!("--title={title}"))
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

const HELP_KEYS: [(&str, &str); 12] = [
    ("Ctrl+N / Ctrl+O", "New / Open"),
    ("Ctrl+T", "Free Transform"),
    ("Ctrl+J", "Duplicate layer"),
    ("Ctrl+E", "Merge down"),
    ("Ctrl+Z", "Undo"),
    ("V M L W C", "Move, Marquee, Lasso, Wand, Crop"),
    ("B E S G O", "Brush, Eraser, Clone, Gradient, Dodge"),
    ("[ ]", "Brush size"),
    ("X / D", "Swap / reset colors"),
    ("Alt+wheel", "Zoom"),
    ("Space+drag", "Pan"),
    ("Tab", "Hide panels"),
];
