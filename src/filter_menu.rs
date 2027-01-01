//! The Filter and Image menus, and the dialog that previews a filter's setting.
use eframe::egui;

use super::PhotoRustApp;
use crate::filters::{CURVE_INPUTS, Filter, Turn, curve};

pub(super) struct FilterDialog {
    filter: Filter,
    layer: usize,
    original: Vec<u8>,
    shown: Option<Filter>,
    /// The dialog changes the layer's mask instead of its pixels.
    mask: bool,
    zoom: u32,
    preview: bool,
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
            ui.menu_button("Other", |ui| {
                self.filter_item(ui, HighPass(4), "");
                self.filter_item(ui, Minimum(1), "");
            });
        });
    }

    pub(super) fn image_menu_items(&mut self, ui: &mut egui::Ui) {
        ui.menu_button("Adjustments", |ui| {
            self.filter_item(ui, Filter::Levels(0, 100, 255), "Ctrl+L");
            self.filter_item(ui, Filter::Curves(CURVE_INPUTS), "Ctrl+M");
            self.filter_item(ui, Filter::HueSaturation(0, 0, 0), "Ctrl+U");
            for f in [Filter::BrightnessContrast(0, 0), Filter::Exposure(0), Filter::ColorBalance(0, 0, 0), Filter::BlackWhite, Filter::PhotoFilter(0), Filter::Vibrance(0, 0, 0, 0), Filter::Light(0, 0, 0, 0, 0, 0), Filter::Grain(25, 25, 50)] {
                self.filter_item(ui, f, "");
            }
            let (fg, bg) = (self.fg_color, self.bg_color);
            self.filter_item(ui, Filter::GradientMap([fg[0], fg[1], fg[2]], [bg[0], bg[1], bg[2]]), "");
            self.filter_item(ui, Filter::Invert, "Ctrl+I");
            self.filter_item(ui, Filter::Desaturate, "Ctrl+Shift+U");
        });
        self.filter_item(ui, Filter::AutoTone, "Ctrl+Shift+L");
        self.filter_item(ui, Filter::AutoContrast, "");
        ui.separator();
        self.size_menu_items(ui);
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
        let dots = if filter.has_dialog() { "…" } else { "" };
        let button = egui::Button::new(format!("{}{dots}", filter.label())).shortcut_text(shortcut);
        if ui.add(button).clicked() {
            ui.close_menu();
            self.start_filter(filter);
        }
    }

    /// Runs a filter at once, or opens its dialog when it has a setting.
    pub(super) fn start_filter(&mut self, filter: Filter) {
        if !filter.has_dialog() {
            self.run_filter(filter);
            return;
        }
        let mask = matches!(filter, Filter::Levels(..)) && self.mask_target();
        let Some(active) = self.engine.active.as_ref() else {
            return;
        };
        if mask && let Some(m) = active.current_layer().and_then(|l| l.mask.as_ref()) {
            self.filter_dialog = Some(FilterDialog { filter, layer: active.active_layer, original: m.data.clone(), shown: None, mask, zoom: 1, preview: true });
            return;
        }
        match active.current_layer() {
            Some(layer) if !layer.pixels_locked() && layer.text.is_none() => {
                self.filter_dialog = Some(FilterDialog { filter, layer: active.active_layer, original: layer.pixels.clone(), shown: None, mask, zoom: 1, preview: true });
            }
            _ => self.set_status("The layer is locked or is a type layer", true),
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
            if matches!(d.filter, Filter::GaussianBlur(_) | Filter::BoxBlur(_))
                && let Some(layer) = self.engine.active.as_ref().and_then(|a| a.layers.get(d.layer))
            {
                preview_box(ui, layer, &mut d.zoom);
            }
            if let Some((name, mut value, low, high)) = d.filter.setting() {
                if ui.add(egui::Slider::new(&mut value, low..=high).text(name).logarithmic(high > 100)).changed() {
                    d.filter = d.filter.with_setting(value);
                }
            }
            adjustment_controls(ui, &mut d.filter);
            ui.checkbox(&mut d.preview, "Preview");
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ok |= ui.button("OK").clicked();
                cancel |= ui.button("Cancel").clicked();
            });
        });
        // Preview once the slider is released, so that large pictures stay responsive.
        let wanted = d.preview && !(ok || cancel) && d.shown != Some(d.filter) && !ctx.input(|i| i.pointer.any_down());
        let hide = !d.preview && d.shown.is_some();
        if ok || cancel || wanted || hide {
            let shown = wanted.then_some(d.filter);
            if d.mask {
                self.engine.preview_mask_filter(d.layer, &d.original, shown);
            } else {
                self.engine.preview_filter(d.layer, &d.original, shown);
            }
            self.force_full_upload = true;
        }
        if ok && d.mask {
            self.engine.filter_mask(d.filter);
        } else if ok {
            self.run_filter(d.filter);
        } else if !cancel {
            if wanted {
                d.shown = Some(d.filter);
            } else if hide {
                d.shown = None;
            }
            self.filter_dialog = Some(d);
        }
    }
}

/// The middle of the layer, close up.
fn preview_box(ui: &mut egui::Ui, layer: &crate::canvas::Layer, zoom: &mut u32) {
    const SIDE: u32 = 200;
    let span = SIDE / *zoom;
    let (x0, y0) = (layer.width.saturating_sub(span) / 2, layer.height.saturating_sub(span) / 2);
    let mut image = egui::ColorImage::new([span as usize; 2], egui::Color32::TRANSPARENT);
    for y in 0..span.min(layer.height) {
        for x in 0..span.min(layer.width) {
            let [r, g, b, a] = layer.get_pixel(x0 + x, y0 + y);
            image.pixels[(y * span + x) as usize] = egui::Color32::from_rgba_unmultiplied(r, g, b, a);
        }
    }
    let texture = ui.ctx().load_texture("filter-preview", image, egui::TextureOptions::NEAREST);
    ui.image((texture.id(), egui::vec2(SIDE as f32, SIDE as f32)));
    ui.horizontal(|ui| {
        if ui.button("−").on_hover_text("Zoom out").clicked() {
            *zoom = (*zoom / 2).max(1);
        }
        ui.label(format!("{}%", *zoom * 100));
        if ui.button("+").on_hover_text("Zoom in").clicked() {
            *zoom = (*zoom * 2).min(8);
        }
    });
}

fn adjustment_controls(ui: &mut egui::Ui, filter: &mut Filter) {
    match filter {
        Filter::Levels(black, gamma, white) => {
            ui.add(egui::Slider::new(black, 0..=253).text("Shadows"));
            let mut mid = f32::from(*gamma) / 100.0;
            if ui.add(egui::Slider::new(&mut mid, 0.1..=9.99).logarithmic(true).text("Midtones")).changed() {
                *gamma = (mid * 100.0).round() as u16;
            }
            ui.add(egui::Slider::new(white, 2..=255).text("Highlights"));
        }
        Filter::HueSaturation(hue, saturation, lightness) => {
            ui.add(egui::Slider::new(hue, -180..=180).text("Hue"));
            ui.add(egui::Slider::new(saturation, -100..=100).text("Saturation"));
            ui.add(egui::Slider::new(lightness, -100..=100).text("Lightness"));
        }
        Filter::Curves(points) => curve_editor(ui, points),
        other => {
            for (name, value, low, high) in other.fields() {
                ui.add(egui::Slider::new(value, low..=high).text(name));
            }
        }
    }
}

/// A grid with the curve; each of the five points is dragged up or down.
fn curve_editor(ui: &mut egui::Ui, points: &mut [u8; 5]) {
    use egui::{Color32, Pos2, Sense, Stroke};
    let (r, drag) = ui.allocate_exact_size(egui::Vec2::splat(256.0), Sense::click_and_drag());
    let at = |x: f32, y: f32| Pos2::new(r.left() + x / 255.0 * r.width(), r.bottom() - y / 255.0 * r.height());
    let p = ui.painter();
    p.rect_filled(r, 0.0, Color32::from_gray(40));
    let grid = Stroke::new(1.0_f32, Color32::from_gray(70));
    for i in 0..=4 {
        let v = i as f32 * 63.75;
        p.line_segment([at(v, 0.0), at(v, 255.0)], grid);
        p.line_segment([at(0.0, v), at(255.0, v)], grid);
    }
    p.line_segment([at(0.0, 0.0), at(255.0, 255.0)], grid);
    if let Some(pos) = drag.interact_pointer_pos() {
        let x = (pos.x - r.left()) / r.width() * 255.0;
        let nearest = (0..5).min_by_key(|&i| (f32::from(CURVE_INPUTS[i]) - x).abs() as i32).unwrap_or(0);
        points[nearest] = ((r.bottom() - pos.y) / r.height() * 255.0).clamp(0.0, 255.0) as u8;
    }
    let line = curve(*points).iter().enumerate().map(|(x, &y)| at(x as f32, f32::from(y))).collect();
    p.add(egui::Shape::line(line, Stroke::new(1.5_f32, Color32::WHITE)));
    for (x, y) in CURVE_INPUTS.into_iter().zip(*points) {
        p.circle_filled(at(f32::from(x), f32::from(y)), 4.0, Color32::WHITE);
    }
}
