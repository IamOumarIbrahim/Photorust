//! Filter > Liquify: a workspace with its own preview of the active layer.
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, TextureHandle, Vec2};

use super::PhotoRustApp;
use crate::canvas::Layer;
use crate::liquify::{self, Brush, Field};

/// The longest side of the preview; larger layers are shown smaller.
const PREVIEW: u32 = 1200;

pub(super) struct Workspace {
    /// The layer, possibly scaled down by `scale`.
    src: Layer,
    scale: f32,
    /// Canvas position of the layer.
    origin: (f32, f32),
    field: Field,
    pub(super) shown: Vec<u8>,
    texture: Option<TextureHandle>,
    /// In canvas pixels, to be replayed on the full layer.
    pub(super) strokes: Vec<liquify::Stroke>,
    tool: Brush,
    /// Brush diameter in canvas pixels.
    size: f32,
    pressure: f32,
    last: Option<(f32, f32)>,
}

impl PhotoRustApp {
    pub(super) fn start_liquify(&mut self) {
        let Some(layer) = self.engine.active.as_ref().and_then(|a| a.current_layer()) else {
            return;
        };
        if layer.locked && !layer.background || layer.adjustment.is_some() || layer.group || layer.width == 0 || layer.height == 0 {
            self.set_status("Liquify needs an unlocked pixel layer", true);
            return;
        }
        let mut src = layer.clone();
        let scale = (PREVIEW as f32 / layer.width.max(layer.height) as f32).min(1.0);
        if scale < 1.0 {
            let (w, h) = (((layer.width as f32 * scale) as u32).max(1), ((layer.height as f32 * scale) as u32).max(1));
            if let Some(full) = image::ImageBuffer::<image::Rgba<u8>, _>::from_raw(layer.width, layer.height, layer.pixels.as_slice()) {
                src.pixels = image::imageops::thumbnail(&full, w, h).into_raw();
                (src.width, src.height) = (w, h);
            }
        }
        let field = Field::new(src.width as usize, src.height as usize);
        let size = (layer.width.min(layer.height) as f32 / 5.0).clamp(10.0, 600.0);
        self.liquify = Some(Workspace { shown: src.pixels.clone(), scale, origin: (layer.x as f32, layer.y as f32), src, field, texture: None, strokes: Vec::new(), tool: Brush::Forward, size, pressure: 50.0, last: None });
    }

    pub(super) fn render_liquify(&mut self, ctx: &egui::Context) {
        let Some(mut w) = self.liquify.take() else {
            return;
        };
        let (mut ok, mut cancel) = (false, ctx.input(|i| i.key_pressed(egui::Key::Escape)));
        let room = ctx.screen_rect().size() * 0.88;
        egui::Modal::new(egui::Id::new("liquify")).show(ctx, |ui| {
            ui.set_width(room.x);
            ui.vertical_centered(|ui| ui.strong("Liquify"));
            ui.separator();
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(130.0);
                    for (tool, name) in Brush::ALL {
                        ui.selectable_value(&mut w.tool, tool, name);
                    }
                });
                let side = Vec2::new((room.x - 390.0).max(100.0), (room.y - 60.0).max(100.0));
                let (area, response) = ui.allocate_exact_size(side, Sense::click_and_drag());
                w.canvas(ui, area, &response);
                ui.vertical(|ui| {
                    ui.strong("Brush Tool Options");
                    ui.add(egui::Slider::new(&mut w.size, 2.0..=2000.0).logarithmic(true).text("Size"));
                    ui.add(egui::Slider::new(&mut w.pressure, 1.0..=100.0).text("Pressure"));
                    if ui.button("Restore All").clicked() {
                        w.strokes.clear();
                        w.field = Field::new(w.src.width as usize, w.src.height as usize);
                        w.shown.clone_from(&w.src.pixels);
                        w.texture = None;
                    }
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        ok = ui.button("OK").clicked();
                        cancel |= ui.button("Cancel").clicked();
                    });
                });
            });
        });
        if ok {
            if !w.strokes.is_empty() {
                match self.engine.liquify(&w.strokes) {
                    Ok(()) => self.force_full_upload = true,
                    Err(e) => self.set_status(e.to_string(), true),
                }
            }
        } else if !cancel {
            self.liquify = Some(w);
        }
    }
}

impl Workspace {
    fn canvas(&mut self, ui: &mut egui::Ui, area: Rect, response: &egui::Response) {
        let (pw, ph) = (self.src.width as f32, self.src.height as f32);
        let zoom = (area.width() / pw).min(area.height() / ph);
        let picture = Rect::from_center_size(area.center(), Vec2::new(pw, ph) * zoom);
        let to_preview = |p: Pos2| ((p.x - picture.left()) / zoom, (p.y - picture.top()) / zoom);
        // The brush in preview pixels.
        let radius = (self.size * 0.5 * self.scale).max(1.0);
        let pointer = response.interact_pointer_pos();
        if let Some(at) = pointer.filter(|_| response.is_pointer_button_down_on() || response.clicked()) {
            let p = to_preview(at);
            if self.last != Some(p) {
                if self.last.is_none() {
                    self.strokes.push(liquify::Stroke { tool: self.tool, points: Vec::new(), radius: radius / self.scale, pressure: self.pressure });
                }
                let touched = self.field.drag(self.tool, self.last.unwrap_or(p), p, radius, self.pressure);
                self.field.render(&self.src, &mut self.shown, touched);
                if let Some(s) = self.strokes.last_mut() {
                    s.points.push((p.0 / self.scale + self.origin.0, p.1 / self.scale + self.origin.1));
                }
                self.last = Some(p);
                self.texture = None;
            }
        }
        if !response.is_pointer_button_down_on() {
            self.last = None;
        }
        let texture = self.texture.get_or_insert_with(|| {
            let mut shown = self.shown.clone();
            // Frozen parts are tinted red.
            for (p, &f) in shown.as_chunks_mut::<4>().0.iter_mut().zip(&self.field.frozen) {
                if f > 0.0 {
                    let k = f * 0.5;
                    *p = [(f32::from(p[0]) * (1.0 - k) + 255.0 * k) as u8, (f32::from(p[1]) * (1.0 - k)) as u8, (f32::from(p[2]) * (1.0 - k)) as u8, p[3].max((k * 255.0) as u8)];
                }
            }
            let image = egui::ColorImage::from_rgba_unmultiplied([self.src.width as usize, self.src.height as usize], &shown);
            ui.ctx().load_texture("liquify", image, egui::TextureOptions::LINEAR)
        });
        let painter = ui.painter_at(area);
        painter.rect_filled(area, 0.0, Color32::from_gray(30));
        painter.rect_filled(picture, 0.0, Color32::from_gray(90));
        painter.image(texture.id(), picture, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
        if let Some(at) = response.hover_pos().or(pointer) {
            painter.circle_stroke(at, radius * zoom, Stroke::new(1.0_f32, Color32::WHITE));
        }
    }
}
