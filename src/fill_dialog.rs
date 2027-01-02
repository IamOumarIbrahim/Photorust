//! The Edit > Fill dialog, and the gradient fill layer.
use eframe::egui;

use super::PhotoRustApp;
use crate::filters::Filter;
use crate::style::BlendMode;

const CONTENTS: [&str; 6] = ["Foreground Color", "Background Color", "Black", "50% Gray", "White", "Pattern"];

#[derive(Default)]
pub(super) struct FillDialog {
    contents: usize,
    mode: BlendMode,
    opacity: u8,
    preserve: bool,
}

impl PhotoRustApp {
    pub(super) fn start_fill(&mut self) {
        if self.engine.active.is_some() {
            self.fill_dialog = Some(FillDialog { opacity: 100, ..Default::default() });
        }
    }

    pub(super) fn add_gradient_fill_layer(&mut self) {
        let rgb = |c: [u8; 4]| [c[0], c[1], c[2]];
        match self.engine.add_adjustment_layer(Filter::gradient_fill(rgb(self.fg_color), rgb(self.bg_color))) {
            Ok(_) => self.force_full_upload = true,
            Err(e) => self.set_status(e.to_string(), true),
        }
    }

    pub(super) fn render_fill_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.fill_dialog.take() else {
            return;
        };
        let (mut ok, mut cancel) = ctx.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
        egui::Modal::new(egui::Id::new("fill_dialog")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.vertical_centered(|ui| ui.strong("Fill"));
            ui.separator();
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(270.0);
                    ui.horizontal(|ui| {
                        ui.label("Contents:");
                        egui::ComboBox::from_id_salt("fill_contents").width(160.0).selected_text(CONTENTS[d.contents]).show_ui(ui, |ui| {
                            for (i, name) in CONTENTS.iter().enumerate() {
                                ui.selectable_value(&mut d.contents, i, *name);
                            }
                        });
                    });
                    if d.contents == 5 {
                        ui.label("Edit > Define Pattern sets the tile. Mode and opacity do not apply.");
                    }
                    ui.add_space(8.0);
                    ui.label("Blending");
                    ui.group(|ui| {
                        ui.horizontal(|ui| {
                            ui.label("Mode:");
                            egui::ComboBox::from_id_salt("fill_mode").width(160.0).selected_text(d.mode.label()).show_ui(ui, |ui| {
                                for mode in BlendMode::ALL {
                                    ui.selectable_value(&mut d.mode, mode, mode.label());
                                }
                            });
                        });
                        ui.horizontal(|ui| {
                            ui.label("Opacity:");
                            ui.add(egui::DragValue::new(&mut d.opacity).range(0..=100).suffix("%"));
                        });
                        ui.checkbox(&mut d.preserve, "Preserve Transparency");
                    });
                });
                ui.vertical(|ui| {
                    let size = egui::vec2(86.0, 24.0);
                    ok |= ui.add_sized(size, egui::Button::new("OK")).clicked();
                    cancel |= ui.add_sized(size, egui::Button::new("Cancel")).clicked();
                });
            });
        });
        if ok {
            let rgb = |c: [u8; 4]| [c[0], c[1], c[2]];
            let color = match d.contents {
                0 => rgb(self.fg_color),
                1 => rgb(self.bg_color),
                2 => [0; 3],
                3 => [128; 3],
                _ => [255; 3],
            };
            // A pattern covers fully; mode and opacity are for the flat colors.
            let done = if d.contents == 5 { self.engine.fill_pattern() } else { self.engine.fill_with(color, f32::from(d.opacity) / 100.0, d.mode, d.preserve) };
            match done {
                Ok(()) => self.force_full_upload = true,
                Err(e) => self.set_status(e.to_string(), true),
            }
        } else if !cancel {
            self.fill_dialog = Some(d);
        }
    }
}
