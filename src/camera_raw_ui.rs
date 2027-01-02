//! Filter > Camera Raw: a large preview beside every Camera Raw control.
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Vec2};

use super::PhotoRustApp;
use crate::canvas::Layer;
use crate::filters::Filter;

/// The longest side of the preview, in pixels.
const PREVIEW: u32 = 1200;
const GLOW_OFF: [i16; 6] = [0, 30, 50, 0, 0, 0];

pub(super) struct Workspace {
    /// The layer, shrunk for the preview.
    source: Layer,
    pub(super) basic: [i16; 12],
    pub(super) curve: [i16; 4],
    pub(super) mixer: [[i16; 3]; 8],
    pub(super) glow: [i16; 6],
    /// Show the layer as it was.
    before: bool,
    shown: Option<(Vec<Filter>, Layer, egui::TextureHandle)>,
}

impl Workspace {
    /// The edits that change something, in the order they are applied.
    fn filters(&self) -> Vec<Filter> {
        let mut out = Vec::new();
        if self.basic != [0; 12] {
            out.push(Filter::CameraRaw(self.basic));
        }
        if self.curve != [0; 4] || self.mixer != [[0; 3]; 8] {
            out.push(Filter::CameraRawMix(self.curve, self.mixer));
        }
        if self.glow[0] > 0 {
            out.push(Filter::CameraRawGlow(self.glow));
        }
        out
    }
}

impl PhotoRustApp {
    pub(super) fn start_camera_raw(&mut self) {
        let Some(layer) = self.engine.active.as_ref().and_then(|a| a.current_layer()) else {
            return;
        };
        if layer.pixels_locked() || layer.text.is_some() || layer.adjustment.is_some() || layer.group || layer.width == 0 || layer.height == 0 {
            self.set_status("The layer is locked or is a type layer", true);
            return;
        }
        let mut source = layer.clone();
        let longest = layer.width.max(layer.height);
        if longest > PREVIEW {
            let shrink = |side: u32| (side * PREVIEW / longest).max(1);
            if let Some(full) = image::ImageBuffer::<image::Rgba<u8>, _>::from_raw(layer.width, layer.height, layer.pixels.as_slice()) {
                source.pixels = image::imageops::thumbnail(&full, shrink(layer.width), shrink(layer.height)).into_raw();
                (source.width, source.height) = (shrink(layer.width), shrink(layer.height));
            }
        }
        self.camera_raw = Some(Workspace { source, basic: [0; 12], curve: [0; 4], mixer: [[0; 3]; 8], glow: GLOW_OFF, before: false, shown: None });
    }

    pub(super) fn render_camera_raw(&mut self, ctx: &egui::Context) {
        let Some(mut w) = self.camera_raw.take() else {
            return;
        };
        let (mut ok, mut cancel) = ctx.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
        let selected = self.engine.active.as_ref().is_some_and(|a| a.selection.is_some());
        let room = ctx.screen_rect().size() - Vec2::new(40.0, 40.0);
        egui::Modal::new(egui::Id::new("camera_raw")).show(ctx, |ui| {
            ui.set_width(room.x);
            ui.vertical_centered(|ui| ui.strong("Camera Raw"));
            ui.separator();
            // Worked out again once the slider is let go, to keep dragging smooth.
            let wanted = if w.before { Vec::new() } else { w.filters() };
            if w.shown.as_ref().is_none_or(|(made, ..)| *made != wanted && !ctx.input(|i| i.pointer.any_down())) {
                let mut picture = w.source.clone();
                for filter in &wanted {
                    filter.apply(&mut picture);
                }
                let image = egui::ColorImage::from_rgba_unmultiplied([picture.width as usize, picture.height as usize], &picture.pixels);
                let texture = ui.ctx().load_texture("camera-raw", image, egui::TextureOptions::LINEAR);
                w.shown = Some((wanted, picture, texture));
                ui.ctx().request_repaint();
            }
            let Some((_, picture, texture)) = &w.shown else { return };
            let height = (room.y - 60.0).max(200.0);
            ui.horizontal_top(|ui| {
                let (area, response) = ui.allocate_exact_size(Vec2::new((room.x - 340.0).max(100.0), height), Sense::hover());
                let size = Vec2::new(picture.width as f32, picture.height as f32);
                let zoom = (area.width() / size.x).min(area.height() / size.y);
                let placed = Rect::from_center_size(area.center(), size * zoom);
                ui.painter().rect_filled(area, 0.0, Color32::from_gray(30));
                ui.painter().image(texture.id(), placed, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                let under = response.hover_pos().filter(|p| placed.contains(*p)).and_then(|p| {
                    let p = (p - placed.min) / zoom;
                    super::extras_ui::readout(picture, picture.x + p.x as i32, picture.y + p.y as i32)
                });
                ui.vertical(|ui| {
                    ui.set_width(320.0);
                    super::extras_ui::rgb_histogram(ui, &picture.pixels);
                    ui.label(under.map_or_else(|| "R \u{2013}  G \u{2013}  B \u{2013}".to_string(), |[r, g, b]| format!("R {r}  G {g}  B {b}")));
                    ui.checkbox(&mut w.before, "Show original");
                    if selected {
                        ui.label("OK changes only the selection.");
                    }
                    ui.separator();
                    egui::ScrollArea::vertical().max_height((height - 220.0).max(80.0)).auto_shrink([false, false]).show(ui, |ui| {
                        let mut basic = Filter::CameraRaw(w.basic);
                        super::filter_menu::adjustment_controls(ui, &mut basic);
                        if let Filter::CameraRaw(values) = basic {
                            w.basic = values;
                        }
                        ui.collapsing("Curve and Color Mixer", |ui| {
                            let mut mix = Filter::CameraRawMix(w.curve, w.mixer);
                            super::filter_menu::adjustment_controls(ui, &mut mix);
                            if let Filter::CameraRawMix(curve, mixer) = mix {
                                (w.curve, w.mixer) = (curve, mixer);
                            }
                        });
                        ui.collapsing("Glow", |ui| {
                            let mut glow = Filter::CameraRawGlow(w.glow);
                            super::filter_menu::adjustment_controls(ui, &mut glow);
                            if let Filter::CameraRawGlow(values) = glow {
                                w.glow = values;
                            }
                        });
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                        let size = egui::vec2(86.0, 24.0);
                        ok |= ui.add_sized(size, egui::Button::new("OK")).clicked();
                        cancel |= ui.add_sized(size, egui::Button::new("Cancel")).clicked();
                    });
                });
            });
        });
        if ok {
            self.apply_camera_raw(&w.filters());
        } else if !cancel {
            self.camera_raw = Some(w);
        }
    }

    /// Each edit is recorded by Actions on its own; together they are one undo step.
    fn apply_camera_raw(&mut self, filters: &[Filter]) {
        if filters.is_empty() {
            return;
        }
        self.engine.begin_task();
        let done = filters.iter().try_for_each(|&f| self.engine.apply_filter(f));
        self.engine.end_task("Camera Raw");
        match done {
            Ok(()) => self.set_status("Camera Raw applied", false),
            Err(e) => self.set_status(e.to_string(), true),
        }
        self.force_full_upload = true;
    }
}
