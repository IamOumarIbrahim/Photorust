//! Window > Timelapse: start, pause and export the recording.
use eframe::egui;

use super::{FileDialogKind, PhotoRustApp};

impl PhotoRustApp {
    pub(super) fn render_timelapse(&mut self, ctx: &egui::Context) {
        if !self.show_timelapse {
            return;
        }
        let Some(active) = self.engine.active.as_ref() else { return };
        let (recording, frames) = active.timelapse.as_ref().map_or((false, 0), |t| (t.recording, t.len()));
        let started = active.timelapse.is_some();
        let (mut open, mut toggle, mut export) = (true, false, false);
        egui::Window::new("Timelapse").open(&mut open).resizable(false).default_pos([500.0, 120.0]).show(ctx, |ui| {
            ui.label(format!("Up to {} px, high quality", crate::timelapse::MAX_SIDE));
            if started {
                ui.label(if recording { "\u{25cf} Recording" } else { "Paused" });
                ui.label(format!("{frames} frame{}", if frames == 1 { "" } else { "s" }));
            }
            egui::ComboBox::from_label("Speed").selected_text(format!("{}x", self.timelapse_speed)).show_ui(ui, |ui| {
                for speed in [0.5, 1.0, 2.0, 4.0] {
                    ui.selectable_value(&mut self.timelapse_speed, speed, format!("{speed}x"));
                }
            });
            ui.horizontal(|ui| {
                let label = match (recording, started) {
                    (true, _) => "Pause",
                    (false, true) => "Resume",
                    (false, false) => "Start",
                };
                toggle = ui.button(label).clicked();
                export = ui.add_enabled(frames > 0, egui::Button::new("Export\u{2026}")).clicked();
            });
            ui.weak("Kept until the document is closed");
        });
        self.show_timelapse = open;
        if toggle {
            let result = if recording { self.engine.timelapse_pause() } else { self.engine.timelapse_start() };
            if let Err(e) = result {
                self.set_status(e.to_string(), true);
            }
        }
        if export {
            self.open_native_file_dialog(FileDialogKind::Timelapse);
        }
    }

    pub(super) fn export_timelapse_to(&mut self, path: std::path::PathBuf) {
        let path = if path.extension().is_none() { path.with_extension("mp4") } else { path };
        match self.engine.export_timelapse(&path, self.timelapse_speed) {
            Ok(_) => self.set_status(format!("Exported to {}", path.display()), false),
            Err(e) => self.set_status(format!("Export failed: {e}"), true),
        }
    }
}
