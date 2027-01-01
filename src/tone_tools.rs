//! Gradient (G), and Dodge, Burn and Sponge (O).
use super::Turned;
use eframe::egui::{self, Color32, Painter, Pos2, Rect, Stroke};

use super::PhotoRustApp;
use crate::canvas::{DirtyRect, Layer, ToolKind};
use crate::mask::Mask;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum GradientStyle {
    #[default]
    Linear,
    Radial,
    Angle,
    Reflected,
    Diamond,
}

impl GradientStyle {
    pub(super) const ALL: [(Self, &'static str); 5] =
        [(Self::Linear, "Linear"), (Self::Radial, "Radial"), (Self::Angle, "Angle"), (Self::Reflected, "Reflected"), (Self::Diamond, "Diamond")];

    /// How far `p` is from the first color (0) to the second (1) for a drag from `from` to `to`.
    pub(super) fn position(self, from: Pos2, to: Pos2, p: Pos2) -> f32 {
        let (along, d) = (to - from, p - from);
        let length = along.length_sq();
        let across = egui::Vec2::new(-along.y, along.x);
        match self {
            Self::Linear => d.dot(along) / length,
            Self::Reflected => (d.dot(along) / length).abs(),
            Self::Radial => (d.length_sq() / length).sqrt(),
            Self::Diamond => (d.dot(along).abs() + d.dot(across).abs()) / length,
            Self::Angle => (d.dot(across).atan2(d.dot(along)) / std::f32::consts::TAU).rem_euclid(1.0),
        }
        .clamp(0.0, 1.0)
    }
}

#[derive(Default)]
pub(super) struct ToneState {
    pub(super) style: GradientStyle,
    pub(super) reverse: bool,
    gradient_start: Option<Pos2>,
    /// How strongly the current stroke has touched each pixel.
    stroke: Option<Mask>,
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

    /// Foreground at `from` fading to background at `to`, over the layer or its mask.
    pub(super) fn apply_gradient(&mut self, from: Pos2, to: Pos2) {
        let along = to - from;
        if along.length_sq() < 1.0 {
            return;
        }
        let (mut fg, mut bg, opacity) = (self.fg_color, self.bg_color, self.brush_opacity);
        if self.tone.reverse {
            std::mem::swap(&mut fg, &mut bg);
        }
        let style = self.tone.style;
        let masking = self.mask_target();
        self.engine.push_undo_snapshot("Gradient");
        let Some(active) = self.engine.active.as_mut() else { return };
        let (cw, ch) = (active.meta.width, active.meta.height);
        let at = |x: i32, y: i32| {
            let t = style.position(from, to, Pos2::new(x as f32 + 0.5, y as f32 + 0.5));
            std::array::from_fn::<f32, 3, _>(|c| f32::from(fg[c]) + (f32::from(bg[c]) - f32::from(fg[c])) * t)
        };
        let selection = active.selection.clone();
        let Some(layer) = active.current_layer_mut() else { return };
        if masking {
            if let Some(mask) = layer.mask.as_mut() {
                for (x, y) in (0..ch as i32).flat_map(|y| (0..cw as i32).map(move |x| (x, y))) {
                    let cover = f32::from(selection.as_ref().map_or(255, |s| s.coverage(x, y))) / 255.0 * opacity;
                    let [r, g, b] = at(x, y);
                    let gray = 0.299 * r + 0.587 * g + 0.114 * b;
                    let old = f32::from(mask.value(x, y));
                    mask.set(x, y, (old + (gray - old) * cover).round() as u8);
                }
            }
        } else {
            layer.cover(cw, ch, [0; 4]);
            let (lx, ly) = (layer.x, layer.y);
            for y in 0..ch as i32 {
                for x in 0..cw as i32 {
                    let (px, py) = ((x - lx) as u32, (y - ly) as u32);
                    let old = layer.get_pixel(px, py);
                    let (sa, da) = (opacity, f32::from(old[3]) / 255.0);
                    let oa = sa + da * (1.0 - sa);
                    let new = at(x, y);
                    let mix = |c: usize| ((new[c] * sa + f32::from(old[c]) * da * (1.0 - sa)) / oa).round() as u8;
                    layer.set_pixel(px, py, [mix(0), mix(1), mix(2), (oa * 255.0).round() as u8]);
                }
            }
            active.clip_to_selection(None);
        }
        active.mark_dirty();
        self.force_full_upload = true;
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
