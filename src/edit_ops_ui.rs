//! The amount dialog for Select > Modify and Edit > Stroke, and their menu entries.
use eframe::egui;

use super::PhotoRustApp;
use crate::edit_ops::{MAX_MODIFY, Modify};

pub(super) struct AmountDialog {
    /// `None` strokes the selection.
    how: Option<Modify>,
    pub(super) by: u32,
}

impl PhotoRustApp {
    pub(super) fn start_amount(&mut self, how: Option<Modify>) {
        if self.engine.active.as_ref().is_some_and(|a| a.selection.is_some()) {
            self.amount_dialog = Some(AmountDialog { how, by: 2 });
        } else {
            self.set_status("Make a selection first", true);
        }
    }

    pub(super) fn render_amount_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.amount_dialog.take() else {
            return;
        };
        let (mut ok, mut cancel) = ctx.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
        let title = d.how.map_or("Stroke", |how| Modify::ALL.iter().find(|m| m.0 == how).map_or("Modify", |m| m.1));
        egui::Modal::new(egui::Id::new("amount_dialog")).show(ctx, |ui| {
            ui.set_width(240.0);
            ui.vertical_centered(|ui| ui.strong(title));
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(if d.how.is_none() { "Width:" } else { "By:" });
                ui.add(egui::DragValue::new(&mut d.by).range(1..=MAX_MODIFY).suffix(" px"));
            });
            if d.how.is_none() {
                ui.label("Painted in the foreground color, centered on the edge.");
            }
            ui.horizontal(|ui| {
                ok |= ui.button("OK").clicked();
                cancel |= ui.button("Cancel").clicked();
            });
        });
        if ok {
            let done = match d.how {
                Some(how) => self.engine.modify_selection(how, d.by),
                None => {
                    let [r, g, b, _] = self.fg_color;
                    self.engine.stroke_selection(d.by, [r, g, b])
                }
            };
            self.report(done);
        } else if !cancel {
            self.amount_dialog = Some(d);
        }
    }

    /// Crop, Trim and Reveal All in the Image menu.
    pub(super) fn canvas_menu_items(&mut self, ui: &mut egui::Ui) {
        let some = self.engine.active.as_ref().is_some_and(|a| a.selection.is_some());
        if ui.add_enabled(some, egui::Button::new("Crop")).clicked() {
            ui.close_menu();
            let done = self.engine.crop_to_selection();
            self.report(done);
        }
        if ui.button("Trim").clicked() {
            ui.close_menu();
            let done = self.engine.trim();
            self.report(done);
        }
        if ui.button("Reveal All").clicked() {
            ui.close_menu();
            let done = self.engine.reveal_all();
            self.report(done);
        }
    }

    /// Modify, Grow, Similar and Reselect in the Select menu.
    pub(super) fn refine_menu_items(&mut self, ui: &mut egui::Ui) {
        let some = self.engine.active.as_ref().is_some_and(|a| a.selection.is_some());
        let again = self.engine.active.as_ref().is_some_and(|a| a.selection.is_none() && a.deselected.is_some());
        if ui.add_enabled(again, egui::Button::new("Reselect\tCtrl+Shift+D")).clicked() {
            ui.close_menu();
            let done = self.engine.reselect();
            self.report(done);
        }
        ui.menu_button("Modify", |ui| {
            for (how, name) in Modify::ALL {
                if ui.add_enabled(some, egui::Button::new(format!("{name}\u{2026}"))).clicked() {
                    ui.close_menu();
                    self.start_amount(Some(how));
                }
            }
        });
        for (label, similar) in [("Grow", false), ("Similar", true)] {
            if ui.add_enabled(some, egui::Button::new(label)).clicked() {
                ui.close_menu();
                let done = self.engine.grow_selection(similar);
                self.report(done);
            }
        }
    }
}
