//! One brush or eraser stroke: flow builds up dab by dab, opacity caps the stroke.
use crate::canvas::{DirtyRect, Layer};
use eframe::egui::Pos2;

#[derive(Debug, Clone, Copy)]
pub struct Brush {
    pub radius: f32,
    pub hardness: f32,
    pub opacity: f32,
    pub flow: f32,
    /// 0 follows the pointer exactly, 1 lags the most.
    pub smoothing: f32,
    pub square: bool,
    pub color: [u8; 4],
    pub erase: bool,
}

pub struct Stroke {
    brush: Brush,
    before: Layer,
    /// How much of the stroke each pixel has received, 0 to 1.
    cover: Vec<f32>,
    /// Where the last dab was placed, in layer pixels.
    last: Pos2,
}

impl Stroke {
    /// Starts a stroke with a dab at `at`, in layer pixels.
    pub fn begin(layer: &mut Layer, brush: Brush, at: Pos2) -> (Self, Option<DirtyRect>) {
        let cover = vec![0.0; layer.width as usize * layer.height as usize];
        let mut stroke = Self { brush, before: layer.clone(), cover, last: at };
        let dirty = stroke.dab(layer, at);
        (stroke, dirty)
    }

    /// Paints on toward the pointer at `to`.
    pub fn extend(&mut self, layer: &mut Layer, to: Pos2) -> Option<DirtyRect> {
        let from = self.last;
        let end = from + (to - from) * (1.0 - 0.9 * self.brush.smoothing.clamp(0.0, 1.0));
        let length = (end - from).length();
        if length <= 0.0 || (layer.width, layer.height) != (self.before.width, self.before.height) {
            return None;
        }
        let count = (length / (self.brush.radius * 0.2).max(1.0)).ceil() as u32;
        let mut dirty = None;
        for i in 1..=count {
            if let Some(d) = self.dab(layer, from + (end - from) * (i as f32 / count as f32)) {
                DirtyRect::merge_into(&mut dirty, d);
            }
        }
        self.last = end;
        dirty
    }

    fn dab(&mut self, layer: &mut Layer, at: Pos2) -> Option<DirtyRect> {
        let b = self.brush;
        let r = b.radius.max(0.5);
        let (x0, y0) = ((at.x - r).floor().max(0.0) as u32, (at.y - r).floor().max(0.0) as u32);
        let x1 = ((at.x + r).ceil().max(0.0) as u32).min(layer.width);
        let y1 = ((at.y + r).ceil().max(0.0) as u32).min(layer.height);
        if x0 >= x1 || y0 >= y1 {
            return None;
        }
        for y in y0..y1 {
            for x in x0..x1 {
                let (dx, dy) = (x as f32 + 0.5 - at.x, y as f32 + 0.5 - at.y);
                let d = if b.square { dx.abs().max(dy.abs()) } else { dx.hypot(dy) } / r;
                if d > 1.0 {
                    continue;
                }
                let shape = ((1.0 - d) / (1.0 - b.hardness).max(0.001)).min(1.0);
                let shape = if b.hardness >= 0.999 { 1.0 } else { shape };
                let cover = &mut self.cover[(y * layer.width + x) as usize];
                *cover += shape * b.flow.clamp(0.0, 1.0) * (1.0 - *cover);
                let strength = *cover * b.opacity.clamp(0.0, 1.0);
                let old = self.before.get_pixel(x, y);
                layer.set_pixel(x, y, if b.erase { erased(old, strength) } else { over(b.color, old, strength) });
            }
        }
        Some(DirtyRect { x0, y0, x1: x1 - 1, y1: y1 - 1 })
    }
}

fn erased(mut p: [u8; 4], strength: f32) -> [u8; 4] {
    p[3] = (f32::from(p[3]) * (1.0 - strength)).round() as u8;
    if p[3] == 0 { [0; 4] } else { p }
}

fn over(color: [u8; 4], old: [u8; 4], strength: f32) -> [u8; 4] {
    let (sa, da) = (strength * f32::from(color[3]) / 255.0, f32::from(old[3]) / 255.0);
    let out = sa + da * (1.0 - sa);
    if out <= 0.0 {
        return old;
    }
    let mix = |c: usize| ((f32::from(color[c]) * sa + f32::from(old[c]) * da * (1.0 - sa)) / out).round() as u8;
    [mix(0), mix(1), mix(2), (out * 255.0).round() as u8]
}
