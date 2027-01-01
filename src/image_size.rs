//! Image > Image Size (Ctrl+Alt+I) and Canvas Size (Ctrl+Alt+C).
use eframe::egui;

use super::PhotoRustApp;
use crate::canvas::{MAX_CANVAS_DIM, MIN_CANVAS_DIM};

#[derive(Debug, Clone)]
pub(super) struct SizeDialog {
    pub(super) canvas: bool,
    pub(super) width: u32,
    pub(super) height: u32,
    original: (u32, u32),
    linked: bool,
    pub(super) anchor: (u8, u8),
}

impl PhotoRustApp {
    pub(super) fn open_size_dialog(&mut self, canvas: bool) {
        let Some(meta) = self.engine.check_project() else { return };
        self.size_dialog = Some(SizeDialog {
            canvas,
            width: meta.width,
            height: meta.height,
            original: (meta.width, meta.height),
            linked: true,
            anchor: (1, 1),
        });
    }

    pub(super) fn size_menu_items(&mut self, ui: &mut egui::Ui) {
        for (label, keys, canvas) in [("Image Size…", "Ctrl+Alt+I", false), ("Canvas Size…", "Ctrl+Alt+C", true)] {
            if ui.add(egui::Button::new(label).shortcut_text(keys)).clicked() {
                ui.close_menu();
                self.open_size_dialog(canvas);
            }
        }
    }

    pub(super) fn render_size_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut edit) = self.size_dialog.take() else { return };
        let (mut ok, mut cancel) = ctx.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
        let title = if edit.canvas { "Canvas Size" } else { "Image Size" };
        egui::Modal::new(egui::Id::new("size_dialog")).show(ctx, |ui| {
            ui.set_width(300.0);
            ui.heading(title);
            ui.label(format!("Current: {} × {} px", edit.original.0, edit.original.1));
            let range = MIN_CANVAS_DIM..=MAX_CANVAS_DIM;
            let (ow, oh) = (f64::from(edit.original.0), f64::from(edit.original.1));
            ui.horizontal(|ui| {
                ui.label("Width");
                if ui.add(egui::DragValue::new(&mut edit.width).range(range.clone()).suffix(" px")).changed()
                    && !edit.canvas
                    && edit.linked
                {
                    edit.height = (f64::from(edit.width) * oh / ow).round().max(1.0) as u32;
                }
                ui.label("Height");
                if ui.add(egui::DragValue::new(&mut edit.height).range(range.clone()).suffix(" px")).changed()
                    && !edit.canvas
                    && edit.linked
                {
                    edit.width = (f64::from(edit.height) * ow / oh).round().max(1.0) as u32;
                }
            });
            if edit.canvas {
                ui.label("Anchor");
                egui::Grid::new("anchor").spacing([2.0, 2.0]).show(ui, |ui| {
                    for row in 0..3 {
                        for column in 0..3 {
                            let on = edit.anchor == (column, row);
                            if ui.selectable_label(on, if on { "●" } else { "○" }).clicked() {
                                edit.anchor = (column, row);
                            }
                        }
                        ui.end_row();
                    }
                });
            } else {
                ui.checkbox(&mut edit.linked, "Keep proportions");
            }
            ui.separator();
            ui.horizontal(|ui| {
                ok |= ui.button("OK").clicked();
                cancel |= ui.button("Cancel").clicked();
            });
        });
        if ok {
            self.apply_size(&edit);
        } else if !cancel {
            self.size_dialog = Some(edit);
        }
    }

    fn apply_size(&mut self, edit: &SizeDialog) {
        let done = if edit.canvas {
            self.engine.resize_canvas(edit.width, edit.height, edit.anchor, self.bg_color)
        } else {
            self.engine.resize_image(edit.width, edit.height)
        };
        match done {
            Ok(()) => {
                self.force_full_upload = true;
                self.canvas_texture = None;
                self.fit_on_screen();
            }
            Err(e) => self.set_status(e.to_string(), true),
        }
    }
}
