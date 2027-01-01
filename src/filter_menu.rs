//! The Filter and Image menus, and the dialog that previews a filter's setting.
use eframe::egui;

use super::PhotoRustApp;
use crate::filters::{Filter, Turn};

pub(super) struct FilterDialog {
    filter: Filter,
    layer: usize,
    original: Vec<u8>,
    shown: Option<Filter>,
}

impl PhotoRustApp {
    pub(super) fn filter_menu(&mut self, ui: &mut egui::Ui) {
        ui.menu_button("Filter", |ui| {
            use Filter::*;
            let groups: [(&str, &[Filter]); 5] = [
                ("Blur", &[GaussianBlur(4), BoxBlur(4)]),
                ("Sharpen", &[UnsharpMask(100)]),
                ("Noise", &[AddNoise(20), Median(2)]),
                ("Pixelate", &[Mosaic(10)]),
                ("Stylize", &[Emboss, FindEdges]),
            ];
            for (name, filters) in groups {
                ui.menu_button(name, |ui| {
                    for &f in filters {
                        self.filter_item(ui, f, "");
                    }
                });
            }
            ui.menu_button("Other", |ui| self.filter_item(ui, HighPass(4), ""));
        });
    }

    pub(super) fn image_menu_items(&mut self, ui: &mut egui::Ui) {
        ui.menu_button("Adjustments", |ui| {
            self.filter_item(ui, Filter::Invert, "Ctrl+I");
            self.filter_item(ui, Filter::Desaturate, "Ctrl+Shift+U");
        });
        self.filter_item(ui, Filter::AutoTone, "Ctrl+Shift+L");
        self.filter_item(ui, Filter::AutoContrast, "");
        ui.separator();
        ui.menu_button("Image Rotation", |ui| {
            for (label, turn) in [("180°", Turn::Half), ("90° Clockwise", Turn::Clockwise), ("90° Counter Clockwise", Turn::CounterClockwise)] {
                if ui.button(label).clicked() {
                    ui.close_menu();
                    match self.engine.rotate_canvas(turn) {
                        Ok(()) => self.force_full_upload = true,
                        Err(e) => self.set_status(e.to_string(), true),
                    }
                }
            }
        });
        ui.separator();
    }

    fn filter_item(&mut self, ui: &mut egui::Ui, filter: Filter, shortcut: &str) {
        let dots = if filter.setting().is_some() { "…" } else { "" };
        let button = egui::Button::new(format!("{}{dots}", filter.label())).shortcut_text(shortcut);
        if ui.add(button).clicked() {
            ui.close_menu();
            self.start_filter(filter);
        }
    }

    /// Runs a filter at once, or opens its dialog when it has a setting.
    pub(super) fn start_filter(&mut self, filter: Filter) {
        if filter.setting().is_none() {
            self.run_filter(filter);
            return;
        }
        let Some(active) = self.engine.active.as_ref() else {
            return;
        };
        match active.current_layer() {
            Some(layer) if !layer.locked => {
                self.filter_dialog = Some(FilterDialog { filter, layer: active.active_layer, original: layer.pixels.clone(), shown: None });
            }
            _ => self.set_status("The layer is locked", true),
        }
    }

    fn run_filter(&mut self, filter: Filter) {
        match self.engine.apply_filter(filter) {
            Ok(()) => {
                self.force_full_upload = true;
                self.set_status(format!("{} applied", filter.label()), false);
            }
            Err(e) => self.set_status(e.to_string(), true),
        }
    }

    pub(super) fn render_filter_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.filter_dialog.take() else {
            return;
        };
        let (mut ok, mut cancel) = ctx.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
        // A modal: nothing else can change the layer while its preview is showing.
        egui::Modal::new(egui::Id::new("filter_dialog")).backdrop_color(egui::Color32::from_black_alpha(20)).show(ctx, |ui| {
            ui.set_width(280.0);
            ui.heading(d.filter.label());
            if let Some((name, mut value, low, high)) = d.filter.setting() {
                if ui.add(egui::Slider::new(&mut value, low..=high).text(name).logarithmic(high > 100)).changed() {
                    d.filter = d.filter.with_setting(value);
                }
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ok |= ui.button("OK").clicked();
                cancel |= ui.button("Cancel").clicked();
            });
        });
        // Preview once the slider is released, so that large pictures stay responsive.
        let wanted = !(ok || cancel) && d.shown != Some(d.filter) && !ctx.input(|i| i.pointer.any_down());
        if ok || cancel || wanted {
            self.engine.preview_filter(d.layer, &d.original, wanted.then_some(d.filter));
            self.force_full_upload = true;
        }
        if ok {
            self.run_filter(d.filter);
        } else if !cancel {
            if wanted {
                d.shown = Some(d.filter);
            }
            self.filter_dialog = Some(d);
        }
    }
}
