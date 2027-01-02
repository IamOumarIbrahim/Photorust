//! Window > Actions: record edits and play them back.
use eframe::egui::{self, Color32};

use super::PhotoRustApp;

impl PhotoRustApp {
    pub(super) fn render_actions(&mut self, ctx: &egui::Context) {
        if !self.show_actions {
            return;
        }
        let mut open = true;
        let (mut record, mut stop, mut play, mut delete) = (false, false, None, None);
        egui::Window::new("Actions").open(&mut open).resizable(false).default_pos([300.0, 120.0]).show(ctx, |ui| {
            ui.set_width(260.0);
            let actions = &self.engine.actions;
            for (i, (name, steps)) in actions.saved.iter().enumerate() {
                ui.horizontal(|ui| {
                    if ui.button("\u{25b6}").on_hover_text("Play").clicked() {
                        play = Some(name.clone());
                    }
                    let labels: Vec<String> = steps.iter().map(|s| s.label()).collect();
                    ui.collapsing(name, |ui| {
                        for label in labels {
                            ui.label(label);
                        }
                        if ui.button("Delete").clicked() {
                            delete = Some(i);
                        }
                    });
                });
            }
            ui.separator();
            if let Some(steps) = &actions.recording {
                ui.colored_label(Color32::from_rgb(230, 80, 80), format!("\u{25cf} Recording: {} steps", steps.len()));
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.action_name).hint_text("Name").desired_width(170.0));
                    stop = ui.button("Stop").clicked();
                });
            } else {
                record = ui.button("Record").clicked();
            }
            ui.weak("Filters, fills, sizes, crop and layer commands are recorded. Painting is not.");
        });
        self.show_actions = open;
        let done = if record {
            self.engine.start_action()
        } else if stop {
            let typed = self.action_name.trim().to_string();
            let name = if typed.is_empty() { format!("Action {}", self.engine.actions.saved.len() + 1) } else { typed };
            self.action_name.clear();
            self.engine.stop_action(&name)
        } else if let Some(name) = play {
            let done = self.engine.play_action(&name);
            self.force_full_upload = true;
            done
        } else {
            Ok(())
        };
        if let Err(e) = done {
            self.set_status(e.to_string(), true);
        }
        if let Some(i) = delete {
            self.engine.actions.saved.remove(i);
            if let Err(e) = self.engine.save_actions() {
                self.set_status(e.to_string(), true);
            }
        }
    }
}
