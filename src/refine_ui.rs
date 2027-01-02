//! The Select and Mask and Color Range window, with a preview on black.
use eframe::egui::{self, TextureHandle};

use super::PhotoRustApp;
use crate::refine::{color_range, refine, Refine};

/// The longest side of the preview.
const PREVIEW: u32 = 420;

pub(super) struct RefineDialog {
    /// None for Select and Mask, the picked color for Color Range.
    color: Option<[u8; 3]>,
    fuzziness: u32,
    by: Refine,
    to_mask: bool,
    /// The small picture and, for Select and Mask, its coverage.
    picture: image::RgbaImage,
    source: Vec<u8>,
    scale: f32,
    texture: Option<TextureHandle>,
}

impl PhotoRustApp {
    pub(super) fn open_refine(&mut self, range: bool, to_mask: bool) {
        let source = if range { Ok(Vec::new()) } else { self.engine.refine_source() };
        let source = match source {
            Ok(s) => s,
            Err(_) => return self.set_status("Make a selection or add a layer mask first", true),
        };
        let Some(a) = self.engine.active.as_ref() else { return };
        let Some(mut layer) = a.current_layer().cloned() else { return };
        layer.mask = None;
        let (w, h) = (a.meta.width, a.meta.height);
        let seen = crate::canvas::composite_layers(w, h, std::slice::from_ref(&layer));
        let Some(full) = image::RgbaImage::from_raw(w, h, seen) else { return };
        let scale = (PREVIEW as f32 / w.max(h) as f32).min(1.0);
        let (sw, sh) = (((w as f32 * scale) as u32).max(1), ((h as f32 * scale) as u32).max(1));
        let picture = image::imageops::thumbnail(&full, sw, sh);
        let source = image::GrayImage::from_raw(w, h, source).map_or_else(Vec::new, |m| image::imageops::thumbnail(&m, sw, sh).into_raw());
        let fg = [self.fg_color[0], self.fg_color[1], self.fg_color[2]];
        self.refine = Some(RefineDialog { color: range.then_some(fg), fuzziness: 40, by: Refine::default(), to_mask, picture, source, scale, texture: None });
    }

    pub(super) fn render_refine(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.refine.take() else { return };
        let (mut ok, mut cancel) = ctx.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
        egui::Modal::new(egui::Id::new("refine")).show(ctx, |ui| {
            ui.set_width(PREVIEW as f32);
            ui.vertical_centered(|ui| ui.strong(if d.color.is_some() { "Color Range" } else { "Select and Mask" }));
            ui.separator();
            let mut changed = d.texture.is_none();
            let texture = d.texture.clone();
            if let Some(texture) = texture {
                ui.image((texture.id(), texture.size_vec2()));
            }
            if let Some(color) = &mut d.color {
                ui.horizontal(|ui| {
                    ui.label("Color");
                    changed |= ui.color_edit_button_srgb(color).changed();
                });
                changed |= ui.add(egui::Slider::new(&mut d.fuzziness, 0..=200).text("Fuzziness")).changed();
            } else {
                ui.strong("Global Refinements");
                changed |= ui.add(egui::Slider::new(&mut d.by.smooth, 0..=100).suffix(" px").text("Smooth")).changed();
                changed |= ui.add(egui::Slider::new(&mut d.by.feather, 0..=250).suffix(" px").text("Feather")).changed();
                changed |= ui.add(egui::Slider::new(&mut d.by.contrast, 0..=100).suffix("%").text("Contrast")).changed();
                changed |= ui.add(egui::Slider::new(&mut d.by.shift, -50..=50).suffix(" px").text("Shift Edge")).changed();
            }
            if d.color.is_none() {
                ui.add_space(6.0);
                ui.strong("Output Settings");
            }
            ui.horizontal(|ui| {
                ui.label("Output To:");
                egui::ComboBox::from_id_salt("refine_output").selected_text(if d.to_mask { "Layer Mask" } else { "Selection" }).show_ui(ui, |ui| {
                    ui.selectable_value(&mut d.to_mask, false, "Selection");
                    ui.selectable_value(&mut d.to_mask, true, "Layer Mask");
                });
            });
            if changed {
                let (w, h) = (d.picture.width(), d.picture.height());
                let coverage = match d.color {
                    Some(color) => color_range(d.picture.as_raw(), color, d.fuzziness),
                    None => {
                        // Pixel sizes shrink with the preview.
                        let small = |v: u32| (v as f32 * d.scale).round() as u32;
                        let by = Refine { smooth: small(d.by.smooth), feather: small(d.by.feather), contrast: d.by.contrast, shift: (d.by.shift as f32 * d.scale).round() as i32 };
                        refine(d.source.clone(), w as usize, h as usize, by)
                    }
                };
                let shown: Vec<u8> = d.picture.as_raw().as_chunks::<4>().0.iter().zip(coverage).flat_map(|(p, c)| {
                    let part = |v: u8| (u32::from(v) * u32::from(c) * u32::from(p[3]) / (255 * 255)) as u8;
                    [part(p[0]), part(p[1]), part(p[2]), 255]
                }).collect();
                let image = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &shown);
                d.texture = Some(ui.ctx().load_texture("refine", image, egui::TextureOptions::LINEAR));
                ui.ctx().request_repaint();
            }
            ui.separator();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                let size = egui::vec2(86.0, 24.0);
                ok |= ui.add_sized(size, egui::Button::new("OK")).clicked();
                cancel |= ui.add_sized(size, egui::Button::new("Cancel")).clicked();
            });
        });
        if ok {
            let done = match d.color {
                Some(color) => self.engine.select_color_range(color, d.fuzziness, d.to_mask),
                None => self.engine.select_and_mask(d.by, d.to_mask),
            };
            match done {
                Ok(()) => self.force_full_upload = true,
                Err(e) => self.set_status(e.to_string(), true),
            }
        } else if !cancel {
            self.refine = Some(d);
        }
    }
}
