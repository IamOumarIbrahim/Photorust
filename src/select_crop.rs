//! The marquee selection tools and the crop tool.

use eframe::egui::{self, Color32, CursorIcon, Pos2, Rect, Sense, Stroke, Vec2};

use super::{PhotoRustApp, draw_group_chevron, draw_tool_button_bg, draw_tool_icon};
use crate::canvas::{MIN_CANVAS_DIM, Selection, ToolKind};

const MARQUEES: [ToolKind; 4] =
    [ToolKind::MarqueeRect, ToolKind::MarqueeEllipse, ToolKind::MarqueeRow, ToolKind::MarqueeColumn];

/// How close, in screen points, the pointer must be to grab a crop edge.
const GRAB: f32 = 12.0;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) enum Ratio {
    #[default]
    Free,
    Original,
    Fixed(u32, u32),
}

impl Ratio {
    const ALL: [Ratio; 7] = [
        Ratio::Free,
        Ratio::Original,
        Ratio::Fixed(1, 1),
        Ratio::Fixed(4, 5),
        Ratio::Fixed(5, 4),
        Ratio::Fixed(16, 9),
        Ratio::Fixed(9, 16),
    ];

    fn label(self) -> String {
        match self {
            Ratio::Free => "Ratio".into(),
            Ratio::Original => "Original Ratio".into(),
            Ratio::Fixed(w, h) => format!("{w} : {h}"),
        }
    }

    /// Width divided by height, if the ratio is fixed.
    fn value(self, (cw, ch): (f32, f32)) -> Option<f32> {
        match self {
            Ratio::Free => None,
            Ratio::Original => Some(cw / ch),
            Ratio::Fixed(w, h) => Some(w as f32 / h as f32),
        }
    }
}

#[derive(Default)]
pub(super) struct CropState {
    /// The crop box in canvas pixels; `None` means the whole canvas.
    pub(super) rect: Option<Rect>,
    ratio: Ratio,
    /// The drag in progress: which sides move, the box at its start and the start point.
    drag: Option<(Grab, Rect, Pos2)>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Grab {
    /// -1 moves the left or top side, 1 the right or bottom side, 0 neither.
    Sides(i8, i8),
    Move,
    New,
}

/// The largest box with the given ratio that fits in the canvas, centred.
fn centred(ratio: f32, (cw, ch): (f32, f32)) -> Rect {
    let size = if cw / ch > ratio { Vec2::new(ch * ratio, ch) } else { Vec2::new(cw, cw / ratio) };
    Rect::from_center_size(Pos2::new(cw / 2.0, ch / 2.0), size)
}

/// The crop box after dragging by `delta` from `start`, kept on the canvas.
fn dragged(grab: Grab, start: Rect, from: Pos2, to: Pos2, ratio: Option<f32>, canvas: (f32, f32)) -> Rect {
    let bounds = Rect::from_min_size(Pos2::ZERO, Vec2::new(canvas.0, canvas.1));
    let (sx, sy, start) = match grab {
        Grab::Move => {
            let d = (to - from).clamp(bounds.min - start.min, bounds.max - start.max);
            return start.translate(d);
        }
        Grab::Sides(x, y) => (x, y, start),
        // A new box grows from the press point.
        Grab::New => (1, 1, Rect::from_min_max(from.clamp(bounds.min, bounds.max), from.clamp(bounds.min, bounds.max))),
    };
    let (mut to, from) = (to.clamp(bounds.min, bounds.max), from);
    let (mut sx, mut sy) = (sx, sy);
    if grab == Grab::New {
        (sx, sy) = (if to.x < start.min.x { -1 } else { 1 }, if to.y < start.min.y { -1 } else { 1 });
    } else {
        // Keep the side's offset from the pointer.
        let side = |s: i8, lo: f32, hi: f32| if s < 0 { lo } else { hi };
        to = Pos2::new(side(sx, start.min.x, start.max.x) + to.x - from.x, side(sy, start.min.y, start.max.y) + to.y - from.y)
            .clamp(bounds.min, bounds.max);
    }
    // The opposite side (or the centre line, for an untouched axis) stays put.
    let anchor = Pos2::new(
        match sx { -1 => start.max.x, 1 => start.min.x, _ => start.center().x },
        match sy { -1 => start.max.y, 1 => start.min.y, _ => start.center().y },
    );
    let mut w = if sx == 0 { start.width() } else { (to.x - anchor.x).abs() };
    let mut h = if sy == 0 { start.height() } else { (to.y - anchor.y).abs() };
    if let Some(r) = ratio {
        if sx == 0 {
            w = h * r;
        } else if sy == 0 || w / r >= h {
            h = w / r;
        } else {
            w = h * r;
        }
        // Shrink evenly until the box fits between the anchor and the canvas edges.
        let room = |s: i8, a: f32, max: f32| match s { -1 => a, 1 => max - a, _ => 2.0 * a.min(max - a) };
        let k = (room(sx, anchor.x, canvas.0) / w).min(room(sy, anchor.y, canvas.1) / h).min(1.0);
        (w, h) = (w * k, h * k);
    }
    let side = |s: i8, a: f32, len: f32| match s { -1 => (a - len, a), 1 => (a, a + len), _ => (a - len / 2.0, a + len / 2.0) };
    let ((x0, x1), (y0, y1)) = (side(sx, anchor.x, w), side(sy, anchor.y, h));
    Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(x1, y1))
}

/// The selection made by dragging from `a` to `b` (canvas pixels), limited to the canvas.
fn marquee(tool: ToolKind, a: Pos2, b: Pos2, square: bool, from_centre: bool, (cw, ch): (f32, f32)) -> Option<Selection> {
    let (mut a, mut b) = (a, b);
    if square {
        let side = (b.x - a.x).abs().max((b.y - a.y).abs());
        b = a + Vec2::new(side.copysign(b.x - a.x), side.copysign(b.y - a.y));
    }
    if from_centre {
        a = a - (b - a);
    }
    let r = Rect::from_two_pos(a, b);
    let (mut x0, mut y0) = (r.min.x.round() as i32, r.min.y.round() as i32);
    let (mut x1, mut y1) = (r.max.x.round() as i32, r.max.y.round() as i32);
    let (cw, ch) = (cw as i32, ch as i32);
    if tool == ToolKind::MarqueeRow {
        (x0, x1, y0, y1) = (0, cw, b.y.floor() as i32, b.y.floor() as i32 + 1);
    } else if tool == ToolKind::MarqueeColumn {
        (x0, x1, y0, y1) = (b.x.floor() as i32, b.x.floor() as i32 + 1, 0, ch);
    }
    let ellipse = tool == ToolKind::MarqueeEllipse;
    // An ellipse keeps its shape when it reaches past the canvas; a box is simply trimmed.
    let inside = x1.min(cw) > x0.max(0) && y1.min(ch) > y0.max(0);
    if !ellipse {
        (x0, y0, x1, y1) = (x0.max(0), y0.max(0), x1.min(cw), y1.min(ch));
    }
    inside.then_some(Selection { x0, y0, x1, y1, ellipse, inverted: false })
}

pub(super) fn draw_marquee_icon(p: &egui::Painter, c: Pos2, tool: ToolKind, color: Color32) {
    let pen = Stroke::new(1.4_f32, color);
    let points: Vec<Pos2> = match tool {
        ToolKind::MarqueeEllipse => (0..=32)
            .map(|i| c + Vec2::angled(i as f32 / 32.0 * std::f32::consts::TAU) * 8.0)
            .collect(),
        _ => {
            let (w, h) = match tool {
                ToolKind::MarqueeRow => (9.0, 2.0),
                ToolKind::MarqueeColumn => (2.0, 9.0),
                _ => (8.0, 6.0),
            };
            [(-w, -h), (w, -h), (w, h), (-w, h), (-w, -h)].map(|(x, y)| c + Vec2::new(x, y)).to_vec()
        }
    };
    p.extend(egui::Shape::dashed_line(&points, pen, 3.5, 2.5));
}

impl PhotoRustApp {
    /// The rail button for the marquee tools, with its flyout.
    pub(super) fn marquee_button(&mut self, ui: &mut egui::Ui, size: Vec2) {
        let active = self.tool.is_marquee();
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
        let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
        draw_tool_button_bg(ui, rect, active, resp.hovered());
        draw_tool_icon(ui.painter(), rect, self.last_marquee_tool, active);
        draw_group_chevron(ui.painter(), rect);
        if resp.clicked() {
            self.select_tool(self.last_marquee_tool);
            self.marquee_menu_open = !self.marquee_menu_open;
        } else if resp.hovered() {
            self.marquee_menu_open = true;
            self.shapes_menu_open = false;
        }
        if !self.marquee_menu_open {
            return;
        }
        let area = egui::Area::new(egui::Id::new("marquee_flyout"))
            .fixed_pos(rect.right_top() + Vec2::new(6.0, 0.0))
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    for tool in MARQUEES {
                        if ui.selectable_label(self.tool == tool, tool.label()).clicked() {
                            self.select_tool(tool);
                            self.marquee_menu_open = false;
                        }
                    }
                });
            });
        let bridge = Rect::from_min_max(rect.min, area.response.rect.max).expand(8.0);
        if !ui.input(|i| i.pointer.any_down())
            && ui.input(|i| i.pointer.hover_pos()).is_some_and(|p| !bridge.contains(p))
        {
            self.marquee_menu_open = false;
        }
    }

    pub(super) fn handle_marquee(&mut self, response: &egui::Response, cw: f32, ch: f32, to_canvas: &dyn Fn(Pos2) -> Pos2) {
        let Some(pos) = response.interact_pointer_pos() else {
            return;
        };
        let (shift, alt, origin) = response.ctx.input(|i| (i.modifiers.shift, i.modifiers.alt, i.pointer.press_origin()));
        let line = matches!(self.tool, ToolKind::MarqueeRow | ToolKind::MarqueeColumn);
        if response.drag_started_by(egui::PointerButton::Primary) {
            self.marquee_start = Some(to_canvas(origin.unwrap_or(pos)));
        }
        let selection = if let Some(start) = self.marquee_start {
            marquee(self.tool, start, to_canvas(pos), shift, alt, (cw, ch))
        } else if response.clicked_by(egui::PointerButton::Primary) {
            // A click deselects; the single row and column tools select where clicked.
            let p = to_canvas(pos);
            if line { marquee(self.tool, p, p, false, false, (cw, ch)) } else { None }
        } else {
            return;
        };
        if let Some(a) = self.engine.active.as_mut() {
            a.selection = selection;
        }
        if response.drag_stopped() {
            self.marquee_start = None;
        }
    }

    pub(super) fn select_all(&mut self) {
        if let Some(a) = self.engine.active.as_mut() {
            let (x1, y1) = (a.meta.width as i32, a.meta.height as i32);
            a.selection = Some(Selection { x0: 0, y0: 0, x1, y1, ellipse: false, inverted: false });
        }
    }

    pub(super) fn deselect(&mut self) {
        if let Some(a) = self.engine.active.as_mut() {
            a.selection = None;
        }
    }

    fn invert_selection(&mut self) {
        if let Some(s) = self.engine.active.as_mut().and_then(|a| a.selection.as_mut()) {
            s.inverted = !s.inverted;
        }
    }

    /// Ctrl+A, Ctrl+D, Ctrl+Shift+I, and Enter or Escape while cropping.
    pub(super) fn handle_selection_keys(&mut self, ctx: &egui::Context) -> bool {
        let (ctrl, shift) = ctx.input(|i| (i.modifiers.ctrl || i.modifiers.command, i.modifiers.shift));
        let pressed = |key| ctx.input(|i| i.key_pressed(key));
        if ctrl && pressed(egui::Key::A) {
            self.select_all();
        } else if ctrl && pressed(egui::Key::D) {
            self.deselect();
        } else if ctrl && shift && pressed(egui::Key::I) {
            self.invert_selection();
        } else if self.tool == ToolKind::Crop && pressed(egui::Key::Enter) {
            self.apply_crop();
        } else if self.tool == ToolKind::Crop && pressed(egui::Key::Escape) {
            self.crop = CropState::default();
        } else {
            return false;
        }
        true
    }

    pub(super) fn select_menu(&mut self, ui: &mut egui::Ui) {
        ui.menu_button("Select", |ui| {
            let some = self.engine.active.as_ref().is_some_and(|a| a.selection.is_some());
            if ui.button("All\tCtrl+A").clicked() {
                self.select_all();
                ui.close_menu();
            }
            if ui.add_enabled(some, egui::Button::new("Deselect\tCtrl+D")).clicked() {
                self.deselect();
                ui.close_menu();
            }
            if ui.add_enabled(some, egui::Button::new("Inverse\tCtrl+Shift+I")).clicked() {
                self.invert_selection();
                ui.close_menu();
            }
        });
    }

    pub(super) fn marquee_options(&mut self, ui: &mut egui::Ui) {
        // New, add, subtract, intersect: only "new" works so far.
        for (i, tip) in ["New selection", "Add to selection", "Subtract from selection", "Intersect"].iter().enumerate() {
            let (rect, resp) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
            let p = ui.painter();
            if i == 0 {
                p.rect_filled(rect, 4.0, Color32::from_gray(150));
                resp.on_hover_text(*tip);
            } else {
                resp.on_hover_text(format!("{tip}: not available yet"));
            }
            let color = Color32::from_gray(if i == 0 { 30 } else { 140 });
            let c = rect.center();
            if i == 0 {
                p.rect_filled(Rect::from_center_size(c, Vec2::splat(12.0)), 1.0, color);
            } else {
                for d in [-2.5, 2.5] {
                    let r = Rect::from_center_size(c + Vec2::splat(d), Vec2::splat(11.0));
                    p.rect_stroke(r, 1.0, Stroke::new(1.3_f32, color), egui::StrokeKind::Middle);
                }
            }
        }
        ui.separator();
        ui.add_enabled_ui(false, |ui| {
            ui.label("Feather");
            let _ = ui.button("0 px");
            let _ = ui.checkbox(&mut false, "Anti-alias");
            ui.label("Style");
            let _ = ui.button("Normal");
        });
        ui.separator();
        self.selection_buttons(ui);
    }

    fn selection_buttons(&mut self, ui: &mut egui::Ui) {
        if ui.button("Select All").clicked() {
            self.select_all();
        }
        if ui.button("Deselect").clicked() {
            self.deselect();
        }
    }

    /// Marching ants around the selection.
    pub(super) fn draw_selection(&self, painter: &egui::Painter, canvas: Rect) {
        let shown = self.engine.active.as_ref().and_then(|a| a.selection).filter(|_| self.tool != ToolKind::Crop);
        let Some(s) = shown else {
            return;
        };
        let to_screen = |x: f32, y: f32| canvas.min + Vec2::new(x, y) * self.zoom;
        let r = Rect::from_min_max(to_screen(s.x0 as f32, s.y0 as f32), to_screen(s.x1 as f32, s.y1 as f32));
        let mut outlines = vec![if s.ellipse {
            let radius = r.size() / 2.0;
            (0..=96)
                .map(|i| r.center() + Vec2::angled(i as f32 / 96.0 * std::f32::consts::TAU) * radius)
                .collect()
        } else {
            vec![r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()]
        }];
        if s.inverted {
            outlines.push(vec![canvas.left_top(), canvas.right_top(), canvas.right_bottom(), canvas.left_bottom(), canvas.left_top()]);
        }
        let offset = (painter.ctx().input(|i| i.time) * 12.0) as f32 % 8.0;
        for points in outlines {
            painter.add(egui::Shape::line(points.clone(), Stroke::new(1.0_f32, Color32::BLACK)));
            painter.extend(egui::Shape::dashed_line_with_offset(&points, Stroke::new(1.0_f32, Color32::WHITE), &[4.0], &[4.0], offset));
        }
        painter.ctx().request_repaint_after(std::time::Duration::from_millis(100));
    }

    fn canvas_size(&self) -> Option<(f32, f32)> {
        self.engine.active.as_ref().map(|a| (a.meta.width as f32, a.meta.height as f32))
    }

    pub(super) fn crop_options(&mut self, ui: &mut egui::Ui) {
        let Some(canvas) = self.canvas_size() else {
            return;
        };
        let mut ratio = self.crop.ratio;
        egui::ComboBox::from_id_salt("crop_ratio").selected_text(ratio.label()).show_ui(ui, |ui| {
            for option in Ratio::ALL {
                ui.selectable_value(&mut ratio, option, option.label());
            }
        });
        if ratio != self.crop.ratio {
            self.crop.ratio = ratio;
            self.crop.rect = ratio.value(canvas).map(|r| centred(r, canvas));
        }
        if ui.button("Clear").clicked() {
            self.crop = CropState::default();
        }
        let size = self.crop.rect.map_or(Vec2::new(canvas.0, canvas.1), |r| r.size());
        ui.label(format!("{:.0} × {:.0} px", size.x, size.y));
        ui.separator();
        if ui.button("Cancel").clicked() {
            self.crop = CropState::default();
            self.select_tool(ToolKind::Move);
        }
        if ui.button("✔ Done").clicked() {
            self.apply_crop();
        }
    }

    fn apply_crop(&mut self) {
        let Some(r) = self.crop.rect else {
            return;
        };
        let edge = |v: f32| v.round() as i32;
        match self.engine.crop(edge(r.min.x), edge(r.min.y), edge(r.max.x), edge(r.max.y)) {
            Ok(()) => {
                self.crop = CropState::default();
                self.pan = Vec2::ZERO;
                self.force_full_upload = true;
                self.set_status("Cropped", false);
            }
            Err(e) => self.set_status(format!("Crop failed: {e}"), true),
        }
    }

    /// Drags the crop box and draws it with its thirds grid and corner brackets.
    pub(super) fn handle_crop(&mut self, response: &egui::Response, painter: &egui::Painter, canvas: Rect, size: (f32, f32)) {
        let zoom = self.zoom;
        let to_canvas = |p: Pos2| ((p - canvas.min) / zoom).to_pos2();
        let full = Rect::from_min_size(Pos2::ZERO, Vec2::new(size.0, size.1));
        let rect = self.crop.rect.unwrap_or(full);
        let screen = |r: Rect| Rect::from_min_max(canvas.min + r.min.to_vec2() * zoom, canvas.min + r.max.to_vec2() * zoom);
        let grab_at = |p: Pos2| {
            let r = screen(rect);
            if !r.expand(GRAB).contains(p) {
                return Grab::New;
            }
            let side = |v: f32, lo: f32, hi: f32| if (v - lo).abs() <= GRAB { -1 } else if (v - hi).abs() <= GRAB { 1 } else { 0 };
            match (side(p.x, r.min.x, r.max.x), side(p.y, r.min.y, r.max.y)) {
                (0, 0) => Grab::Move,
                (x, y) => Grab::Sides(x, y),
            }
        };
        if let Some(p) = response.hover_pos() {
            painter.ctx().set_cursor_icon(match grab_at(p) {
                Grab::Move => CursorIcon::Move,
                Grab::New => CursorIcon::Crosshair,
                Grab::Sides(0, _) => CursorIcon::ResizeVertical,
                Grab::Sides(_, 0) => CursorIcon::ResizeHorizontal,
                Grab::Sides(x, y) if x == y => CursorIcon::ResizeNwSe,
                Grab::Sides(..) => CursorIcon::ResizeNeSw,
            });
        }
        if response.drag_started_by(egui::PointerButton::Primary)
            && let Some(at) = response.ctx.input(|i| i.pointer.press_origin())
        {
            self.crop.drag = Some((grab_at(at), rect, to_canvas(at)));
        }
        if let Some((grab, start, from)) = self.crop.drag {
            if let Some(p) = response.interact_pointer_pos() {
                let next = dragged(grab, start, from, to_canvas(p), self.crop.ratio.value(size), size);
                let min = MIN_CANVAS_DIM as f32;
                if next.width() >= min && next.height() >= min {
                    self.crop.rect = Some(next);
                }
            }
            if !response.dragged() {
                self.crop.drag = None;
            }
        }

        let r = screen(self.crop.rect.unwrap_or(full));
        let shade = Color32::from_black_alpha(140);
        for part in [
            Rect::from_min_max(canvas.min, Pos2::new(canvas.max.x, r.min.y)),
            Rect::from_min_max(Pos2::new(canvas.min.x, r.max.y), canvas.max),
            Rect::from_min_max(Pos2::new(canvas.min.x, r.min.y), Pos2::new(r.min.x, r.max.y)),
            Rect::from_min_max(Pos2::new(r.max.x, r.min.y), Pos2::new(canvas.max.x, r.max.y)),
        ] {
            if part.is_positive() {
                painter.rect_filled(part, 0.0, shade);
            }
        }
        let thin = Stroke::new(1.0_f32, Color32::from_white_alpha(200));
        // A dark edge under each line keeps it visible on white pictures.
        let dark = Stroke::new(3.0_f32, Color32::from_black_alpha(90));
        for pen in [dark, thin] {
            painter.rect_stroke(r, 0.0, pen, egui::StrokeKind::Middle);
            for f in [1.0 / 3.0, 2.0 / 3.0] {
                painter.vline(r.min.x + r.width() * f, r.y_range(), pen);
                painter.hline(r.x_range(), r.min.y + r.height() * f, pen);
            }
        }
        let bar = Stroke::new(4.0_f32, Color32::WHITE);
        let len = 18.0_f32.min(r.width() / 3.0).min(r.height() / 3.0);
        for (corner, dx, dy) in [(r.left_top(), 1.0, 1.0), (r.right_top(), -1.0, 1.0), (r.left_bottom(), 1.0, -1.0), (r.right_bottom(), -1.0, -1.0)] {
            painter.line_segment([corner, corner + Vec2::new(len * dx, 0.0)], bar);
            painter.line_segment([corner, corner + Vec2::new(0.0, len * dy)], bar);
        }
        painter.hline((r.center().x - len / 2.0)..=(r.center().x + len / 2.0), r.min.y, bar);
        painter.hline((r.center().x - len / 2.0)..=(r.center().x + len / 2.0), r.max.y, bar);
        painter.vline(r.min.x, (r.center().y - len / 2.0)..=(r.center().y + len / 2.0), bar);
        painter.vline(r.max.x, (r.center().y - len / 2.0)..=(r.center().y + len / 2.0), bar);
    }
}
