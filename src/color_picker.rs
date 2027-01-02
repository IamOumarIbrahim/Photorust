//! The Color Picker dialog: color field, hue strip, HSB, RGB and hex fields, new over current.
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2, ecolor::Hsva};

use super::PhotoRustApp;

pub(super) struct ColorPicker {
    background: bool,
    current: [u8; 4],
    hsv: Hsva,
    hex: String,
}

fn rgb(hsv: Hsva) -> Color32 {
    let [r, g, b] = hsv.to_srgb();
    Color32::from_rgb(r, g, b)
}

/// A rectangle filled by interpolating between the colors of a grid of points.
fn gradient(p: &egui::Painter, r: Rect, nx: u32, ny: u32, at: impl Fn(f32, f32) -> Color32) {
    let mut mesh = egui::Mesh::default();
    for j in 0..=ny {
        for i in 0..=nx {
            let (u, v) = (i as f32 / nx as f32, j as f32 / ny as f32);
            mesh.colored_vertex(r.min + Vec2::new(u * r.width(), v * r.height()), at(u, v));
        }
    }
    for j in 0..ny {
        for i in 0..nx {
            let a = j * (nx + 1) + i;
            mesh.add_triangle(a, a + 1, a + nx + 1);
            mesh.add_triangle(a + 1, a + nx + 2, a + nx + 1);
        }
    }
    p.add(mesh);
}

/// Cyan, magenta, yellow and black in percent.
fn cmyk(rgb: [u8; 3]) -> [u8; 4] {
    let [r, g, b] = rgb.map(|v| f32::from(v) / 255.0);
    let light = r.max(g).max(b);
    let ink = |v: f32| if light == 0.0 { 0.0 } else { (light - v) / light };
    [ink(r), ink(g), ink(b), 1.0 - light].map(|v| (v * 100.0).round() as u8)
}

impl PhotoRustApp {
    pub(super) fn open_color_picker(&mut self, background: bool) {
        let current = if background { self.bg_color } else { self.fg_color };
        let hsv = Hsva::from_srgb([current[0], current[1], current[2]]);
        let hex = format!("{:02x}{:02x}{:02x}", current[0], current[1], current[2]);
        self.color_picker = Some(ColorPicker { background, current, hsv, hex });
    }

    pub(super) fn render_color_picker(&mut self, ctx: &egui::Context) {
        let Some(mut c) = self.color_picker.take() else {
            return;
        };
        let (mut ok, mut cancel) = ctx.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
        let title = if c.background { "Color Picker (Background Color)" } else { "Color Picker (Foreground Color)" };
        egui::Modal::new(egui::Id::new("color_picker")).backdrop_color(Color32::from_black_alpha(30)).show(ctx, |ui| {
            ui.vertical_centered(|ui| ui.strong(title));
            ui.add_space(6.0);
            let before = c.hsv;
            ui.horizontal_top(|ui| {
                let (field, drag) = ui.allocate_exact_size(Vec2::splat(256.0), Sense::click_and_drag());
                gradient(ui.painter(), field, 32, 32, |s, v| rgb(Hsva::new(c.hsv.h, s, 1.0 - v, 1.0)));
                if let Some(p) = drag.interact_pointer_pos() {
                    c.hsv.s = ((p.x - field.left()) / field.width()).clamp(0.0, 1.0);
                    c.hsv.v = 1.0 - ((p.y - field.top()) / field.height()).clamp(0.0, 1.0);
                }
                let mark = field.min + Vec2::new(c.hsv.s, 1.0 - c.hsv.v) * field.size();
                let ring = if c.hsv.v > 0.6 && c.hsv.s < 0.4 { Color32::BLACK } else { Color32::WHITE };
                ui.painter_at(field).circle_stroke(mark, 6.0, Stroke::new(1.2_f32, ring));

                let (strip, drag) = ui.allocate_exact_size(Vec2::new(20.0, 256.0), Sense::click_and_drag());
                gradient(ui.painter(), strip, 1, 60, |_, v| rgb(Hsva::new(1.0 - v, 1.0, 1.0, 1.0)));
                if let Some(p) = drag.interact_pointer_pos() {
                    c.hsv.h = 1.0 - ((p.y - strip.top()) / strip.height()).clamp(0.0, 1.0);
                }
                let y = strip.top() + (1.0 - c.hsv.h) * strip.height();
                ui.painter().rect_stroke(Rect::from_center_size(Pos2::new(strip.center().x, y), Vec2::new(28.0, 6.0)), 1.0, Stroke::new(1.5_f32, Color32::WHITE), StrokeKind::Middle);

                ui.vertical(|ui| {
                    ui.set_width(170.0);
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label("New");
                            let (sw, _) = ui.allocate_exact_size(Vec2::new(60.0, 64.0), Sense::hover());
                            let (top, bottom) = sw.split_top_bottom_at_fraction(0.5);
                            ui.painter().rect_filled(top, 0.0, rgb(c.hsv));
                            ui.painter().rect_filled(bottom, 0.0, Color32::from_rgb(c.current[0], c.current[1], c.current[2]));
                            ui.label("Current");
                        });
                        ui.vertical(|ui| {
                            let pill = |text: &str| egui::Button::new(text).corner_radius(12).min_size(Vec2::new(92.0, 24.0));
                            ok |= ui.add(pill("OK")).clicked();
                            cancel |= ui.add(pill("Cancel")).clicked();
                        });
                    });
                    ui.add_space(8.0);
                    egui::Grid::new("picker_values").num_columns(2).show(ui, |ui| {
                        for (label, value, max, suffix) in [("H", &mut c.hsv.h, 360.0, "°"), ("S", &mut c.hsv.s, 100.0, "%"), ("B", &mut c.hsv.v, 100.0, "%")] {
                            ui.label(label);
                            let mut shown = (*value * max).round();
                            if ui.add(egui::DragValue::new(&mut shown).range(0.0..=max).suffix(suffix)).changed() {
                                *value = shown / max;
                            }
                            ui.end_row();
                        }
                        let mut parts = c.hsv.to_srgb();
                        let mut typed = false;
                        for (label, value) in ["R", "G", "B"].into_iter().zip(&mut parts) {
                            ui.label(label);
                            typed |= ui.add(egui::DragValue::new(value)).changed();
                            ui.end_row();
                        }
                        if typed {
                            c.hsv = Hsva::from_srgb(parts);
                        }
                        ui.label("#");
                        if ui.add(egui::TextEdit::singleline(&mut c.hex).desired_width(60.0)).changed()
                            && c.hex.len() == 6
                            && let Ok(v) = u32::from_str_radix(&c.hex, 16)
                        {
                            c.hsv = Hsva::from_srgb([(v >> 16) as u8, (v >> 8) as u8, v as u8]);
                        }
                        ui.end_row();
                    });
                    // A plain conversion, without a printer profile.
                    let [c_, m, y, k] = cmyk(c.hsv.to_srgb());
                    ui.label(format!("C {c_}%  M {m}%  Y {y}%  K {k}%"));
                });
            });
            ui.horizontal_wrapped(|ui| {
                ui.set_max_width(460.0);
                ui.spacing_mut().item_spacing = Vec2::splat(3.0);
                for &[r, g, b, _] in crate::gui::PALETTE {
                    let (rect, swatch) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::click());
                    ui.painter().rect_filled(rect, 0.0, Color32::from_rgb(r, g, b));
                    ui.painter().rect_stroke(rect, 0.0, Stroke::new(1.0_f32, Color32::from_gray(140)), StrokeKind::Inside);
                    if swatch.clicked() {
                        c.hsv = Hsva::from_srgb([r, g, b]);
                    }
                }
            });
            if c.hsv != before {
                let [r, g, b] = c.hsv.to_srgb();
                // Leave a hex value being typed as it is.
                if !c.hex.eq_ignore_ascii_case(&format!("{r:02x}{g:02x}{b:02x}")) {
                    c.hex = format!("{r:02x}{g:02x}{b:02x}");
                }
            }
        });
        if ok {
            let [r, g, b] = c.hsv.to_srgb();
            *(if c.background { &mut self.bg_color } else { &mut self.fg_color }) = [r, g, b, 255];
        } else if !cancel {
            self.color_picker = Some(c);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::cmyk;

    #[test]
    fn test_cmyk_of_black_white_and_primaries_is_exact() {
        assert_eq!(cmyk([0, 0, 0]), [0, 0, 0, 100]);
        assert_eq!(cmyk([255, 255, 255]), [0, 0, 0, 0]);
        assert_eq!(cmyk([255, 0, 0]), [0, 100, 100, 0]);
        assert_eq!(cmyk([0, 0, 128]), [100, 100, 0, 50]);
    }
}
