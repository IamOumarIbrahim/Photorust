//! View > Guides: the New Guide dialog and the lines on the canvas.
use eframe::egui::{self, Color32, Painter, Pos2, Rect, Stroke};

use super::PhotoRustApp;
use super::view_turn::Turned;

/// A guide under the pointer: one being moved, or a new one from a ruler.
pub(super) struct GuideDrag {
    index: Option<usize>,
    vertical: bool,
}

/// How near the pointer must be to pick a guide up, in screen points.
const GRAB: f32 = 4.0;

/// The shift that puts an edge or the middle of `lo..hi` on the nearest guide within `reach`.
pub(super) fn guide_snap(lo: f32, hi: f32, guides: &[f32], reach: f32) -> Option<f32> {
    guides
        .iter()
        .flat_map(|g| [lo, (lo + hi) * 0.5, hi].map(|edge| g - edge))
        .filter(|d| d.abs() <= reach)
        .min_by(|a, b| a.abs().total_cmp(&b.abs()))
}

pub(super) struct GuideDialog {
    vertical: bool,
    position: i32,
}

impl PhotoRustApp {
    pub(super) fn guides_menu(&mut self, ui: &mut egui::Ui) {
        let open = self.engine.active.is_some();
        ui.menu_button("Guides", |ui| {
            if ui.add_enabled(open, egui::Button::new("New Guide…")).clicked() {
                self.guide_dialog = Some(GuideDialog { vertical: true, position: 0 });
                ui.close_menu();
            }
            let any = self.engine.active.as_ref().is_some_and(|a| !a.guides.is_empty());
            if ui.add_enabled(any, egui::Button::new("Clear Guides")).clicked() {
                self.engine.clear_guides();
                ui.close_menu();
            }
        });
        ui.checkbox(&mut self.show_guides, "Show Guides\tCtrl+;");
        ui.checkbox(&mut self.lock_guides, "Lock Guides\tCtrl+Alt+;");
    }

    /// Guide positions along one direction, for snapping.
    pub(super) fn guide_positions(&self, vertical: bool) -> Vec<f32> {
        let Some(active) = self.engine.active.as_ref().filter(|_| self.show_guides) else {
            return Vec::new();
        };
        active.guides.iter().filter(|g| g.vertical == vertical).map(|g| g.position as f32).collect()
    }

    /// Drags guides out of the rulers and, with the Move tool, moves them.
    /// True while the pointer belongs to a guide, so that no tool acts on it.
    pub(super) fn handle_guide_drag(&mut self, ui: &mut egui::Ui, viewport: &egui::Response, full: Rect, canvas: Rect, turn: Turned) -> bool {
        if self.engine.active.is_none() {
            return false;
        }
        // Where the pointer is on the canvas, in pixels.
        let zoom = self.zoom;
        let pixels = |p: Pos2| (turn.off(p) - canvas.min) / zoom;
        let mut released = None;
        if self.layout.show_rulers && self.view_angle == 0.0 && !self.view_flip {
            let view = viewport.rect;
            let bars = [
                (false, Rect::from_min_max(Pos2::new(view.left(), full.top()), Pos2::new(view.right(), view.top()))),
                (true, Rect::from_min_max(Pos2::new(full.left(), view.top()), Pos2::new(view.left(), view.bottom()))),
            ];
            for (vertical, bar) in bars {
                let r = ui.interact(bar, egui::Id::new(("ruler", vertical)), egui::Sense::drag());
                if r.drag_started_by(egui::PointerButton::Primary) {
                    self.guide_drag = Some(GuideDrag { index: None, vertical });
                    self.show_guides = true;
                }
                if r.drag_stopped() {
                    released = r.interact_pointer_pos();
                }
            }
        }
        if self.tool == crate::canvas::ToolKind::Move && self.show_guides && !self.lock_guides && self.transform.is_none() {
            let near = |p: Pos2| {
                let at = pixels(p);
                self.engine.active.as_ref()?.guides.iter().position(|g| {
                    let from = if g.vertical { at.x } else { at.y };
                    (from - g.position as f32).abs() * zoom <= GRAB
                })
            };
            let pressed_at = ui.input(|i| i.pointer.press_origin());
            if viewport.drag_started_by(egui::PointerButton::Primary)
                && let Some(index) = pressed_at.and_then(near)
                && let Some(g) = self.engine.active.as_ref().and_then(|a| a.guides.get(index))
            {
                self.guide_drag = Some(GuideDrag { index: Some(index), vertical: g.vertical });
            }
            if let Some(vertical) = viewport.hover_pos().and_then(near).and_then(|i| self.engine.active.as_ref()?.guides.get(i)).map(|g| g.vertical) {
                ui.ctx().set_cursor_icon(if vertical { egui::CursorIcon::ResizeHorizontal } else { egui::CursorIcon::ResizeVertical });
            }
        }
        let Some(GuideDrag { index, vertical }) = self.guide_drag else {
            return false;
        };
        if viewport.drag_stopped() {
            released = viewport.interact_pointer_pos();
        }
        if let Some(p) = released {
            self.guide_drag = None;
            let at = pixels(p);
            let position = (if vertical { at.x } else { at.y }).round() as i32;
            let Some(meta) = self.engine.check_project() else {
                return true;
            };
            let limit = if vertical { meta.width } else { meta.height } as i32;
            // Let go off the view or off the picture: the guide is dropped.
            let kept = (viewport.rect.contains(p) && (0..=limit).contains(&position)).then_some(position);
            let done = match (index, kept) {
                (Some(index), position) => self.engine.move_guide(index, position),
                (None, Some(position)) => self.engine.add_guide(vertical, position),
                (None, None) => Ok(()),
            };
            self.report(done);
        } else if !ui.input(|i| i.pointer.primary_down()) {
            self.guide_drag = None;
        } else if let Some(p) = ui.input(|i| i.pointer.latest_pos()) {
            let stroke = Stroke::new(1.0_f32, Color32::from_rgb(0, 200, 255));
            let painter = ui.painter_at(viewport.rect);
            let (a, b) = if vertical {
                (Pos2::new(p.x, viewport.rect.top()), Pos2::new(p.x, viewport.rect.bottom()))
            } else {
                (Pos2::new(viewport.rect.left(), p.y), Pos2::new(viewport.rect.right(), p.y))
            };
            painter.line_segment([a, b], stroke);
        }
        true
    }

    pub(super) fn draw_guides(&self, painter: &Painter, canvas: Rect, turn: Turned) {
        let Some(active) = self.engine.active.as_ref().filter(|_| self.show_guides) else {
            return;
        };
        let stroke = Stroke::new(1.0_f32, Color32::from_rgb(0, 200, 255));
        for g in &active.guides {
            let offset = g.position as f32 * self.zoom;
            let (a, b) = if g.vertical {
                let x = canvas.left() + offset;
                (Pos2::new(x, canvas.top()), Pos2::new(x, canvas.bottom()))
            } else {
                let y = canvas.top() + offset;
                (Pos2::new(canvas.left(), y), Pos2::new(canvas.right(), y))
            };
            turn.line(painter, a, b, stroke);
        }
    }

    pub(super) fn render_guide_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.guide_dialog.take() else {
            return;
        };
        let Some((width, height)) = self.engine.check_project().map(|m| (m.width as i32, m.height as i32)) else {
            return;
        };
        let (mut ok, mut cancel) = ctx.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
        egui::Modal::new(egui::Id::new("guide_dialog")).show(ctx, |ui| {
            ui.set_width(240.0);
            ui.vertical_centered(|ui| ui.strong("New Guide"));
            ui.separator();
            ui.label("Orientation");
            ui.radio_value(&mut d.vertical, false, "Horizontal");
            ui.radio_value(&mut d.vertical, true, "Vertical");
            ui.horizontal(|ui| {
                ui.label("Position");
                let limit = if d.vertical { width } else { height };
                ui.add(egui::DragValue::new(&mut d.position).range(0..=limit).suffix(" px"));
            });
            ui.horizontal(|ui| {
                ok |= ui.button("OK").clicked();
                cancel |= ui.button("Cancel").clicked();
            });
        });
        if ok {
            let added = self.engine.add_guide(d.vertical, d.position);
            self.report(added);
        } else if !cancel {
            self.guide_dialog = Some(d);
        }
    }
}
