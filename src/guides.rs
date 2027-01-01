//! View > Guides: the New Guide dialog and the lines on the canvas.
use eframe::egui::{self, Color32, Painter, Pos2, Rect, Stroke};

use super::PhotoRustApp;
use super::view_turn::Turned;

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
