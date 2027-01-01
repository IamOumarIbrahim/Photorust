//! The Edit > Fade dialog, with a live preview.
use eframe::egui;

use super::PhotoRustApp;
use crate::fade::faded;
use crate::style::BlendMode;

pub(super) struct FadeDialog {
    opacity: f32,
    mode: BlendMode,
    size: (u32, u32),
    before: Vec<u8>,
    after: Vec<u8>,
    shown: Option<(f32, BlendMode)>,
}

impl PhotoRustApp {
    pub(super) fn start_fade(&mut self) {
        match self.engine.fade_source() {
            Some(crate::engine::FadeSource { size, before, after }) => {
                self.fade_dialog = Some(FadeDialog { opacity: 100.0, mode: BlendMode::Normal, size, before, after, shown: None });
            }
            None => self.set_status("Nothing to fade", true),
        }
    }

    fn show_pixels(&mut self, pixels: Vec<u8>) {
        if let Some(active) = self.engine.active.as_mut()
            && let Some(layer) = active.current_layer_mut()
        {
            layer.pixels = pixels;
            active.mark_dirty();
            self.force_full_upload = true;
        }
    }

    pub(super) fn render_fade_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.fade_dialog.take() else {
            return;
        };
        let (mut ok, mut cancel) = ctx.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
        egui::Modal::new(egui::Id::new("fade_dialog")).backdrop_color(egui::Color32::from_black_alpha(20)).show(ctx, |ui| {
            ui.set_width(280.0);
            ui.heading("Fade");
            ui.add(egui::Slider::new(&mut d.opacity, 0.0..=100.0).max_decimals(0).suffix("%").text("Opacity"));
            egui::ComboBox::from_label("Mode").selected_text(d.mode.label()).show_ui(ui, |ui| {
                for mode in BlendMode::ALL {
                    ui.selectable_value(&mut d.mode, mode, mode.label());
                }
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ok |= ui.button("OK").clicked();
                cancel |= ui.button("Cancel").clicked();
            });
        });
        let wanted = (d.opacity, d.mode);
        if ok || cancel {
            // The engine fades from the untouched result, so that undo returns to it.
            self.show_pixels(d.after.clone());
            if ok && let Err(e) = self.engine.fade(d.opacity / 100.0, d.mode) {
                self.set_status(e.to_string(), true);
            }
            return;
        }
        if d.shown != Some(wanted) && !ctx.input(|i| i.pointer.any_down()) {
            self.show_pixels(faded(d.size, &d.before, &d.after, d.opacity / 100.0, d.mode));
            d.shown = Some(wanted);
        }
        self.fade_dialog = Some(d);
    }
}
