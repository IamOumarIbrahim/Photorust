//! The Pen tool: click for corners, drag for curves, drag an anchor to move it.
use eframe::egui::{self, Color32, Painter, Pos2, Rect, Shape, Stroke};

use super::{PhotoRustApp, Turned};
use crate::path::{Anchor, MAX_ANCHORS};

/// What the pointer is doing between press and release.
#[derive(Clone, Copy)]
pub(super) enum PenDrag {
    /// Pulling the curve handles out of the newest anchor.
    Handles(usize),
    Move(usize),
}

/// How near the pointer must be to pick an anchor, in screen points.
const GRAB: f32 = 8.0;

impl PhotoRustApp {
    pub(super) fn handle_pen(&mut self, response: &egui::Response, to_canvas: &dyn Fn(Pos2) -> Pos2) {
        let zoom = self.zoom;
        let (pressed, released, pointer) = response
            .ctx
            .input(|i| (i.pointer.primary_pressed(), i.pointer.primary_released(), i.pointer.interact_pos()));
        let Some(active) = self.engine.active.as_mut() else { return };
        if pressed
            && response.contains_pointer()
            && let Some(p) = pointer
        {
            let path = active.path.get_or_insert_default();
            let at = to_canvas(p);
            let near = |a: &Anchor| at.distance(Pos2::from(a.point)) * zoom <= GRAB;
            self.pen_drag = match path.anchors.iter().position(near) {
                Some(0) if !path.closed && path.anchors.len() > 1 => {
                    path.closed = true;
                    None
                }
                Some(i) => Some(PenDrag::Move(i)),
                None => {
                    // A finished path gives way to a new one.
                    if path.closed {
                        *path = Default::default();
                    }
                    (path.anchors.len() < MAX_ANCHORS).then(|| {
                        path.anchors.push(Anchor::corner([at.x, at.y]));
                        PenDrag::Handles(path.anchors.len() - 1)
                    })
                }
            };
        }
        if let (Some(drag), Some(p), Some(path)) = (self.pen_drag, pointer, active.path.as_mut()) {
            let to: [f32; 2] = to_canvas(p).into();
            match drag {
                PenDrag::Handles(i) => {
                    if let Some(a) = path.anchors.get_mut(i) {
                        let pulled = egui::vec2(to[0] - a.point[0], to[1] - a.point[1]).length() * zoom > 3.0;
                        a.handle_out = pulled.then_some(to);
                        a.handle_in = pulled.then(|| [2.0 * a.point[0] - to[0], 2.0 * a.point[1] - to[1]]);
                    }
                }
                PenDrag::Move(i) => {
                    if let Some(a) = path.anchors.get_mut(i) {
                        let by = [to[0] - a.point[0], to[1] - a.point[1]];
                        let shift = |h: [f32; 2]| [h[0] + by[0], h[1] + by[1]];
                        *a = Anchor { point: to, handle_in: a.handle_in.map(shift), handle_out: a.handle_out.map(shift) };
                    }
                }
            }
        }
        if released {
            self.pen_drag = None;
        }
    }

    /// Backspace: removes the last anchor, opening a closed path first.
    pub(super) fn remove_last_anchor(&mut self) {
        let Some(active) = self.engine.active.as_mut() else { return };
        if let Some(path) = active.path.as_mut() {
            if path.closed {
                path.closed = false;
            } else {
                path.anchors.pop();
            }
            if path.anchors.is_empty() {
                active.path = None;
            }
        }
    }

    pub(super) fn path_to_selection(&mut self) {
        match self.engine.select_path() {
            Ok(()) => self.set_status("Path selected", false),
            Err(e) => self.set_status(e.to_string(), true),
        }
    }

    pub(super) fn draw_path(&self, painter: &Painter, canvas: Rect, turn: Turned) {
        let Some(path) = self.engine.active.as_ref().and_then(|a| a.path.as_ref()) else { return };
        let screen = |x: f32, y: f32| turn.on(canvas.min + egui::vec2(x, y) * self.zoom);
        let colour = Color32::from_rgb(56, 189, 248);
        let line: Vec<Pos2> = path.flatten().into_iter().map(|(x, y)| screen(x, y)).collect();
        painter.add(Shape::line(line, Stroke::new(1.5_f32, colour)));
        for a in &path.anchors {
            let at = screen(a.point[0], a.point[1]);
            for h in [a.handle_in, a.handle_out].into_iter().flatten() {
                let end = screen(h[0], h[1]);
                painter.line_segment([at, end], Stroke::new(1.0_f32, colour));
                painter.circle_filled(end, 3.0, colour);
            }
            let square = Rect::from_center_size(at, egui::Vec2::splat(7.0));
            painter.rect_filled(square, 0.0, Color32::WHITE);
            painter.rect_stroke(square, 0.0, Stroke::new(1.0_f32, colour), egui::StrokeKind::Middle);
        }
    }
}
