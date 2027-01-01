//! Rotate View: turns what is on screen about the middle of the canvas. Nothing is edited.
//! Drawing code works as if the view were upright and turns its points here.
use eframe::egui::{self, Color32, Painter, Pos2, Rect, Stroke, emath::Rot2};

#[derive(Clone, Copy)]
pub(super) struct Turned {
    pivot: Pos2,
    angle: f32,
}

impl Turned {
    pub(super) fn new(pivot: Pos2, angle: f32) -> Self {
        Self { pivot, angle }
    }

    /// An upright screen point as it appears.
    pub(super) fn on(self, p: Pos2) -> Pos2 {
        self.pivot + Rot2::from_angle(self.angle) * (p - self.pivot)
    }

    /// A pointer position as it would be in the upright view.
    pub(super) fn off(self, p: Pos2) -> Pos2 {
        self.pivot + Rot2::from_angle(-self.angle) * (p - self.pivot)
    }

    pub(super) fn corners(self, r: Rect) -> [Pos2; 4] {
        [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()].map(|p| self.on(p))
    }

    pub(super) fn line(self, painter: &Painter, a: Pos2, b: Pos2, stroke: Stroke) {
        painter.line_segment([self.on(a), self.on(b)], stroke);
    }

    pub(super) fn fill(self, painter: &Painter, r: Rect, color: Color32) {
        if self.angle == 0.0 {
            painter.rect_filled(r, 0.0, color);
        } else {
            painter.add(egui::Shape::convex_polygon(self.corners(r).to_vec(), color, Stroke::NONE));
        }
    }

    pub(super) fn outline(self, painter: &Painter, r: Rect, stroke: Stroke) {
        painter.add(egui::Shape::closed_line(self.corners(r).to_vec(), stroke));
    }
}
