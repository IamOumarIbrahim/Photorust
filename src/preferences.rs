//! The Preferences window (Ctrl+K).
use eframe::egui;

use super::PhotoRustApp;
use crate::config::EngineConfig;

impl PhotoRustApp {
    pub(super) fn open_preferences(&mut self) {
        self.preferences = Some(self.engine.config.clone());
    }

    pub(super) fn render_preferences(&mut self, ctx: &egui::Context) {
        let Some(mut edit) = self.preferences.take() else {
            return;
        };
        let (mut ok, mut cancel) = ctx.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
        egui::Modal::new(egui::Id::new("preferences")).show(ctx, |ui| {
            ui.set_width(340.0);
            ui.heading("Preferences");
            egui::Grid::new("preference_rows").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
                ui.label("Undo steps");
                ui.add(egui::DragValue::new(&mut edit.max_undo_steps).range(1..=200));
                ui.end_row();
                ui.label("Starting brush size");
                ui.add(egui::DragValue::new(&mut edit.default_brush_size).range(1.0..=500.0).suffix(" px"));
                ui.end_row();
                ui.label("Quick export format");
                ui.horizontal(|ui| {
                    for (value, name) in [("png", "PNG"), ("jpg", "JPEG"), ("gif", "GIF")] {
                        ui.radio_value(&mut edit.default_export_format, value.to_string(), name);
                    }
                });
                ui.end_row();
                ui.label("Export location");
                ui.checkbox(&mut edit.export_to_last_folder, "Start in the last export folder");
                ui.end_row();
            });
            ui.label("Formats in Export As");
            ui.horizontal_wrapped(|ui| {
                let shown = super::export_as::visible_formats(&edit.hidden_export_formats);
                for format in super::export_as::FORMATS {
                    let mut on = shown.contains(&format);
                    // The last one stays ticked.
                    if ui.add_enabled(!on || shown.len() > 1, egui::Checkbox::new(&mut on, format.0)).changed() {
                        edit.hidden_export_formats.retain(|h| h != format.1);
                        if !on {
                            edit.hidden_export_formats.push(format.1.to_string());
                        }
                    }
                }
            });
            ui.separator();
            ui.horizontal(|ui| {
                ok |= ui.button("OK").clicked();
                cancel |= ui.button("Cancel").clicked();
            });
        });
        if ok {
            self.apply_preferences(edit);
        } else if !cancel {
            self.preferences = Some(edit);
        }
    }

    fn apply_preferences(&mut self, edit: EngineConfig) {
        if let Err(e) = self.engine.config_store.save_engine_config(&edit) {
            self.set_status(format!("Preferences not saved: {e}"), true);
        }
        self.brush_size = edit.default_brush_size;
        self.engine.config = edit;
    }
}
