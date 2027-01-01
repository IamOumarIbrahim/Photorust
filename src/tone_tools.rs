//! Gradient (G), and Dodge, Burn and Sponge (O).
use super::Turned;
use eframe::egui::{self, Color32, Painter, Pos2, Rect, Stroke};

use super::PhotoRustApp;
use crate::canvas::{DirtyRect, Layer, ToolKind};
use crate::gradient::{Gradient, GradientStyle, Stop};
use crate::mask::Mask;

#[derive(Default)]
pub(super) struct ToneState {
    pub(super) style: GradientStyle,
    pub(super) reverse: bool,
    /// None runs from the foreground to the background colour.
    pub(super) custom: Option<Gradient>,
    pub(super) editing: bool,
    roughness: f32,
    seed: u32,
    any_color: bool,
    noise_clear: bool,
    /// The editor's Type list shows Noise.
    noise: bool,
    stop: usize,
    /// The custom gradient from when the editor opened, for Cancel.
    before: Option<Option<Gradient>>,
    gradient_start: Option<Pos2>,
    /// How strongly the current stroke has touched each pixel.
    stroke: Option<Mask>,
}

/// The gradient with its stop markers; a click under the bar adds a stop.
fn stop_bar(ui: &mut egui::Ui, gradient: &mut Gradient, chosen: &mut usize, editable: bool) {
    const W: f32 = 320.0;
    let (all, response) = ui.allocate_exact_size(egui::vec2(W + 10.0, 40.0), egui::Sense::click_and_drag());
    let bar = Rect::from_min_size(all.min + egui::vec2(5.0, 0.0), egui::vec2(W, 26.0));
    for i in 0..64 {
        let [r, g, b, a] = gradient.sample(i as f32 / 63.0).map(|v| v.round() as u8);
        let slice = Rect::from_min_size(bar.min + egui::vec2(5.0 * i as f32, 0.0), egui::vec2(5.0, 26.0));
        ui.painter().rect_filled(slice, 0.0, Color32::from_rgba_unmultiplied(r, g, b, a));
    }
    if !editable {
        return;
    }
    if let Some(p) = response.interact_pointer_pos() {
        let at = ((p.x - bar.left()) / W).clamp(0.0, 1.0);
        if response.drag_started() || response.clicked() {
            let near = gradient.stops.iter().position(|s| (s.at - at).abs() * W < 8.0);
            *chosen = near.unwrap_or_else(|| {
                let [r, g, b, a] = gradient.sample(at);
                gradient.stops.push(Stop { at, color: [r, g, b].map(|v| v.round() as u8), opacity: a / 255.0 });
                gradient.stops.len() - 1
            });
        } else if response.dragged()
            && let Some(stop) = gradient.stops.get_mut(*chosen)
        {
            stop.at = at;
        }
    }
    for (i, stop) in gradient.stops.iter().enumerate() {
        let x = bar.left() + stop.at * W;
        let points = vec![egui::pos2(x, bar.bottom() + 1.0), egui::pos2(x + 5.0, bar.bottom() + 12.0), egui::pos2(x - 5.0, bar.bottom() + 12.0)];
        let [r, g, b] = stop.color;
        let edge = if i == *chosen { Color32::from_rgb(45, 140, 235) } else { Color32::from_gray(200) };
        ui.painter().add(egui::Shape::convex_polygon(points, Color32::from_rgb(r, g, b), Stroke::new(1.5_f32, edge)));
    }
}

/// The chosen stop's opacity, colour and location.
fn stop_fields(ui: &mut egui::Ui, gradient: &mut Gradient, chosen: &mut usize) {
    let count = gradient.stops.len();
    *chosen = (*chosen).min(count.saturating_sub(1));
    let Some(stop) = gradient.stops.get_mut(*chosen) else { return };
    let mut delete = false;
    ui.group(|ui| {
        ui.label("Stops");
        let percent = |ui: &mut egui::Ui, label: &str, value: &mut f32| {
            ui.label(label);
            let mut v = *value * 100.0;
            if ui.add(egui::DragValue::new(&mut v).range(0.0..=100.0).max_decimals(0).suffix("%")).changed() {
                *value = v / 100.0;
            }
        };
        ui.horizontal(|ui| percent(ui, "Opacity:", &mut stop.opacity));
        ui.horizontal(|ui| {
            ui.label("Color:");
            ui.color_edit_button_srgb(&mut stop.color);
            percent(ui, "Location:", &mut stop.at);
            delete = ui.add_enabled(count > 2, egui::Button::new("Delete Stop")).clicked();
        });
    });
    if ui.button("Add Stop").clicked() {
        let [r, g, b, a] = gradient.sample(0.5);
        gradient.stops.push(Stop { at: 0.5, color: [r, g, b].map(|v| v.round() as u8), opacity: a / 255.0 });
        *chosen = count;
    } else if delete {
        gradient.stops.remove(*chosen);
    }
}

/// One color pushed by Dodge, Burn or Sponge with strength `k` from 0 to 1.
fn toned(tool: ToolKind, [r, g, b]: [u8; 3], k: f32) -> [u8; 3] {
    let luma = 0.299 * f32::from(r) + 0.587 * f32::from(g) + 0.114 * f32::from(b);
    [r, g, b].map(|v| {
        let n = f32::from(v) / 255.0;
        let out = match tool {
            ToolKind::Dodge => n.powf(1.0 / (1.0 + k)) * 255.0,
            ToolKind::Burn => n.powf(1.0 + k) * 255.0,
            _ => f32::from(v) + (luma - f32::from(v)) * k,
        };
        out.round().clamp(0.0, 255.0) as u8
    })
}

/// Mean color of the 5 by 5 pixels around one, as far as the layer reaches.
fn average(layer: &Layer, x: i32, y: i32) -> [f32; 3] {
    let (mut sum, mut n) = ([0.0; 3], 0.0);
    for yy in (y - 2).max(0)..(y + 3).min(layer.height as i32) {
        for xx in (x - 2).max(0)..(x + 3).min(layer.width as i32) {
            let p = layer.get_pixel(xx as u32, yy as u32);
            (0..3).for_each(|c| sum[c] += f32::from(p[c]));
            n += 1.0;
        }
    }
    sum.map(|v| v / n)
}

/// Drags color along the pointer's path: each pixel takes some of the one behind it.
fn smudge(layer: &mut Layer, patch: &Layer, (x0, y0): (i32, i32), (motion, strength): (egui::Vec2, f32), selection: Option<&crate::canvas::Selection>) {
    let steps = motion.length().ceil() as usize;
    if steps == 0 {
        return;
    }
    let (dx, dy) = ((motion.x / steps as f32).round() as i32, (motion.y / steps as f32).round() as i32);
    let inside = |l: &Layer, x: i32, y: i32| x >= 0 && y >= 0 && x < l.width as i32 && y < l.height as i32;
    for _ in 0..steps {
        let was = layer.clone();
        for j in 0..patch.height {
            for i in 0..patch.width {
                let (x, y) = (x0 + i as i32, y0 + j as i32);
                let (px, py) = (x - layer.x, y - layer.y);
                let k = f32::from(patch.get_pixel(i, j)[0]) / 255.0 * strength.min(0.95);
                if k == 0.0 || !inside(layer, px, py) || !inside(layer, px - dx, py - dy) || selection.is_some_and(|s| !s.contains(x, y)) {
                    continue;
                }
                let here = was.get_pixel(px as u32, py as u32);
                let behind = was.get_pixel((px - dx) as u32, (py - dy) as u32);
                layer.set_pixel(px as u32, py as u32, std::array::from_fn(|c| (f32::from(here[c]) + (f32::from(behind[c]) - f32::from(here[c])) * k).round() as u8));
            }
        }
    }
}

impl PhotoRustApp {
    pub(super) fn handle_gradient(
        &mut self,
        response: &egui::Response,
        painter: &Painter,
        canvas: Rect,
        pointer: Option<Pos2>,
    ) {
        let primary = egui::PointerButton::Primary;
        if response.drag_started_by(primary) {
            let origin = response.ctx.input(|i| i.pointer.press_origin());
            let (zoom, view) = (self.zoom, Turned::flipped(canvas.center(), self.view_angle, self.view_flip));
            self.tone.gradient_start = origin.map(|p| ((view.off(p) - canvas.min) / zoom).to_pos2());
        }
        let (Some(start), Some(end)) = (self.tone.gradient_start, pointer) else { return };
        if response.dragged_by(primary) {
            let on_screen = |p: Pos2| Turned::flipped(canvas.center(), self.view_angle, self.view_flip).on(canvas.min + p.to_vec2() * self.zoom);
            painter.line_segment([on_screen(start), on_screen(end)], Stroke::new(1.0_f32, Color32::WHITE));
        }
        if response.drag_stopped() {
            self.tone.gradient_start = None;
            self.apply_gradient(start, end);
        }
    }

    /// The gradient the tool paints with, before Reverse.
    fn current_gradient(&self) -> Gradient {
        let rgb = |[r, g, b, _]: [u8; 4]| [r, g, b];
        self.tone.custom.clone().unwrap_or_else(|| Gradient::two(rgb(self.fg_color), rgb(self.bg_color)))
    }

    pub(super) fn apply_gradient(&mut self, from: Pos2, to: Pos2) {
        let mut gradient = self.current_gradient();
        if self.tone.reverse {
            gradient.stops.iter_mut().for_each(|s| s.at = 1.0 - s.at);
        }
        let masking = self.mask_target();
        if self.engine.paint_gradient(from, to, self.tone.style, &gradient, self.brush_opacity, masking) {
            self.force_full_upload = true;
        }
    }

    pub(super) fn gradient_editor(&mut self, ctx: &egui::Context) {
        if !self.tone.editing || self.tool != ToolKind::Gradient {
            return;
        }
        let mut gradient = self.current_gradient();
        let before = gradient.clone();
        let rgb = |[r, g, b, _]: [u8; 4]| [r, g, b];
        let presets = Gradient::presets(rgb(self.fg_color), rgb(self.bg_color));
        let (mut open, mut reset) = (true, false);
        let (mut accept, mut cancel) = (false, false);
        if self.tone.before.is_none() {
            self.tone.before = Some(self.tone.custom.clone());
        }
        egui::Window::new("Gradient Editor").open(&mut open).resizable(false).collapsible(false).show(ctx, |ui| {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(330.0);
                    ui.label("Presets");
                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        ui.set_width(314.0);
                        for (i, (name, preset)) in presets.iter().enumerate() {
                            if ui.selectable_label(gradient.stops == preset.stops, *name).clicked() {
                                gradient = preset.clone();
                                reset = i == 0;
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Type:");
                        egui::ComboBox::from_id_salt("gradient_type").selected_text(if self.tone.noise { "Noise" } else { "Solid" }).show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.tone.noise, false, "Solid");
                            ui.selectable_value(&mut self.tone.noise, true, "Noise");
                        });
                    });
                    if self.tone.noise {
                        self.noise_controls(ui, &mut gradient);
                    } else {
                        let mut smooth = gradient.smoothness * 100.0;
                        ui.horizontal(|ui| {
                            ui.label("Smoothness:");
                            if ui.add(egui::DragValue::new(&mut smooth).range(0.0..=100.0).suffix("%")).changed() {
                                gradient.smoothness = smooth / 100.0;
                            }
                        });
                    }
                    stop_bar(ui, &mut gradient, &mut self.tone.stop, !self.tone.noise);
                    if !self.tone.noise {
                        stop_fields(ui, &mut gradient, &mut self.tone.stop);
                    }
                });
                ui.vertical(|ui| {
                    let size = egui::vec2(80.0, 24.0);
                    accept |= ui.add_sized(size, egui::Button::new("OK")).clicked();
                    cancel |= ui.add_sized(size, egui::Button::new("Cancel")).clicked();
                });
            });
        });
        if cancel {
            self.tone.custom = self.tone.before.take().flatten();
            self.tone.editing = false;
            return;
        }
        self.tone.editing = open && !accept;
        if !self.tone.editing {
            self.tone.before = None;
        }
        if reset {
            self.tone.custom = None;
        } else if gradient != before {
            self.tone.custom = Some(gradient);
        }
    }

    fn noise_controls(&mut self, ui: &mut egui::Ui, gradient: &mut Gradient) {
        ui.add(egui::Slider::new(&mut self.tone.roughness, 0.0..=1.0).text("Roughness"));
        let mut restrict = !self.tone.any_color;
        if ui.checkbox(&mut restrict, "Restrict Colors").changed() {
            self.tone.any_color = !restrict;
        }
        ui.checkbox(&mut self.tone.noise_clear, "Add Transparency");
        if ui.button("Randomize Noise").clicked() {
            self.tone.seed = self.tone.seed.wrapping_add(0x9E37_79B9);
            *gradient = Gradient::noise(self.tone.seed, self.tone.roughness, restrict, self.tone.noise_clear);
        }
    }

    pub(super) fn handle_toning(&mut self, response: &egui::Response, pointer: Option<Pos2>) {
        let primary = egui::PointerButton::Primary;
        let starts = response.drag_started_by(primary) || response.clicked_by(primary);
        if let Some(at) = pointer
            && (starts || (response.dragged_by(primary) && self.is_painting))
        {
            if starts {
                self.engine.push_undo_snapshot(self.tool.history_name());
                self.is_painting = true;
                self.last_paint_pos = None;
                let size = self.engine.check_project().map(|m| (m.width, m.height));
                self.tone.stroke = size.map(|(w, h)| Mask::filled(w, h, 0));
            }
            let from = self.last_paint_pos.unwrap_or(at);
            self.tone_segment(from, at);
            self.last_paint_pos = Some(at);
        }
        if response.drag_stopped() || response.clicked_by(primary) {
            self.is_painting = false;
            self.last_paint_pos = None;
            self.tone.stroke = None;
        }
    }

    /// Adds to the stroke. A pixel passed over twice in one stroke is not toned twice.
    fn tone_segment(&mut self, from: Pos2, to: Pos2) {
        let radius = self.brush_size * 0.5;
        let (tool, strength, hardness) = (self.tool, self.brush_opacity * 0.5, self.brush_hardness);
        let Some(stroke) = self.tone.stroke.as_mut() else { return };
        let (cw, ch) = (stroke.width as f32, stroke.height as f32);
        let x0 = (from.x.min(to.x) - radius - 1.0).clamp(0.0, cw) as i32;
        let y0 = (from.y.min(to.y) - radius - 1.0).clamp(0.0, ch) as i32;
        let x1 = (from.x.max(to.x) + radius + 2.0).clamp(0.0, cw) as i32;
        let y1 = (from.y.max(to.y) + radius + 2.0).clamp(0.0, ch) as i32;
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let mut patch = Layer::new_filled(String::new(), String::new(), (x1 - x0) as u32, (y1 - y0) as u32, [0, 0, 0, 255]);
        patch.draw_stroke(
            from.x - x0 as f32, from.y - y0 as f32, to.x - x0 as f32, to.y - y0 as f32,
            radius, [255; 4], 1.0, hardness, false,
        );
        let Some(active) = self.engine.active.as_mut() else { return };
        let idx = active.active_layer;
        let selection = active.selection.clone();
        // The untouched pixels are in the undo step taken when the stroke began.
        let Some(before) = active.layer_before_edit(idx).cloned() else { return };
        let Some(layer) = active.layers.get_mut(idx) else { return };
        if tool == ToolKind::Smudge {
            smudge(layer, &patch, (x0, y0), (to - from, strength * 2.0), selection.as_ref());
            active.mark_dirty_rect(DirtyRect { x0: x0 as u32, y0: y0 as u32, x1: x1 as u32 - 1, y1: y1 as u32 - 1 });
            return;
        }
        for y in y0..y1 {
            for x in x0..x1 {
                let touched = patch.get_pixel((x - x0) as u32, (y - y0) as u32)[0];
                if touched <= stroke.coverage(x, y) || selection.as_ref().is_some_and(|s| !s.contains(x, y)) {
                    continue;
                }
                stroke.set(x, y, touched);
                let (px, py) = (x - layer.x, y - layer.y);
                if px < 0 || py < 0 || px as u32 >= layer.width || py as u32 >= layer.height {
                    continue;
                }
                let old = before.get_pixel(px as u32, py as u32);
                let k = strength * f32::from(touched) / 255.0;
                let rgb = [old[0], old[1], old[2]];
                let [r, g, b] = match tool {
                    ToolKind::Blur | ToolKind::Sharpen => {
                        let soft = average(&before, px, py);
                        // Blur moves toward the neighbors' average, Sharpen away from it.
                        let amount = if tool == ToolKind::Blur { k * 2.0 } else { -k * 2.0 };
                        std::array::from_fn(|c| {
                            let v = f32::from(rgb[c]);
                            (v + (soft[c] - v) * amount).round().clamp(0.0, 255.0) as u8
                        })
                    }
                    _ => toned(tool, rgb, k),
                };
                layer.set_pixel(px as u32, py as u32, [r, g, b, old[3]]);
            }
        }
        active.mark_dirty_rect(DirtyRect { x0: x0 as u32, y0: y0 as u32, x1: x1 as u32 - 1, y1: y1 as u32 - 1 });
    }
}
