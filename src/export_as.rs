//! File > Export As (Ctrl+Alt+Shift+W): pick the format and the JPEG quality, then the file.
use eframe::egui;

use super::{FileDialogKind, PhotoRustApp};

pub(super) const FORMATS: [(&str, &str); 7] =
    [("PNG", "png"), ("PSD", "psd"), ("JPG", "jpg"), ("WebP", "webp"), ("TIFF", "tiff"), ("BMP", "bmp"), ("GIF", "gif")];

/// The formats Export As offers; hiding all of them hides none.
pub(super) fn visible_formats(hidden: &[String]) -> Vec<(&'static str, &'static str)> {
    let shown: Vec<_> = FORMATS.into_iter().filter(|f| !hidden.iter().any(|h| h == f.1)).collect();
    if shown.is_empty() { FORMATS.to_vec() } else { shown }
}

pub(super) fn start_folder(config: &crate::config::EngineConfig, fallback: std::path::PathBuf) -> std::path::PathBuf {
    let last = std::path::PathBuf::from(&config.last_export_folder);
    if config.export_to_last_folder && last.is_dir() { last } else { fallback }
}

#[derive(Debug, Clone)]
pub(super) struct ExportDialog {
    pub(super) format: usize,
    pub(super) quality: u8,
    pub(super) progressive: bool,
}

impl PhotoRustApp {
    pub(super) fn open_export_dialog(&mut self) {
        if self.engine.active.is_some() {
            let first = visible_formats(&self.engine.config.hidden_export_formats)[0].1;
            let format = FORMATS.iter().position(|f| f.1 == first).unwrap_or(0);
            self.export_dialog = Some(ExportDialog { format, quality: self.export_quality, progressive: self.export_progressive });
        }
    }

    pub(super) fn render_export_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut edit) = self.export_dialog.take() else { return };
        let (mut ok, mut cancel) = ctx.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
        egui::Modal::new(egui::Id::new("export_dialog")).show(ctx, |ui| {
            ui.set_width(300.0);
            ui.heading("Export As");
            ui.horizontal(|ui| {
                ui.label("Format");
                let shown = visible_formats(&self.engine.config.hidden_export_formats);
                for (i, format) in FORMATS.iter().enumerate().filter(|f| shown.contains(f.1)) {
                    ui.selectable_value(&mut edit.format, i, format.0);
                }
            });
            if FORMATS[edit.format].1 == "jpg" {
                ui.add(egui::Slider::new(&mut edit.quality, 1..=100).text("Quality"));
                ui.checkbox(&mut edit.progressive, "Progressive");
            }
            if FORMATS[edit.format].1 == "psd" {
                ui.label("Keeps layers, masks and groups. Type becomes pixels; effects and adjustments are left out.");
            }
            ui.separator();
            ui.horizontal(|ui| {
                ok |= ui.button("Export").clicked();
                cancel |= ui.button("Cancel").clicked();
            });
        });
        if ok {
            self.export_quality = edit.quality;
            self.export_progressive = edit.progressive;
            self.export_extension = Some(FORMATS[edit.format].1.to_string());
            self.open_native_file_dialog(FileDialogKind::Export);
        } else if !cancel {
            self.export_dialog = Some(edit);
        }
    }
}
