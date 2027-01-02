//! Liquify: brushes that move pixels, kept as where each pixel is taken from.
use serde::{Deserialize, Serialize};

use crate::canvas::Layer;
use crate::engine::RustEngine;
use crate::error::{PhotoRustError, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Brush {
    Forward,
    Reconstruct,
    Twirl,
    Pucker,
    Bloat,
    PushLeft,
    Freeze,
    Thaw,
}

impl Brush {
    pub const ALL: [(Self, &'static str); 8] = [
        (Self::Forward, "Forward Warp"),
        (Self::Reconstruct, "Reconstruct"),
        (Self::Twirl, "Twirl Clockwise"),
        (Self::Pucker, "Pucker"),
        (Self::Bloat, "Bloat"),
        (Self::PushLeft, "Push Left"),
        (Self::Freeze, "Freeze Mask"),
        (Self::Thaw, "Thaw Mask"),
    ];
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Stroke {
    pub tool: Brush,
    /// Canvas pixels.
    pub points: Vec<(f32, f32)>,
    pub radius: f32,
    /// 1 to 100.
    pub pressure: f32,
}

pub struct Field {
    w: usize,
    h: usize,
    /// For each pixel, how far away it is taken from.
    moved: Vec<[f32; 2]>,
    /// 1 where nothing may move.
    pub frozen: Vec<f32>,
}

/// The pixels a dab touched: left, top, right, bottom.
pub type Area = (usize, usize, usize, usize);

impl Field {
    pub fn new(w: usize, h: usize) -> Self {
        Self { w, h, moved: vec![[0.0; 2]; w * h], frozen: vec![0.0; w * h] }
    }

    /// The movement between pixels, for a position in pixel indices.
    fn read(&self, x: f32, y: f32) -> [f32; 2] {
        let (x, y) = (x.clamp(0.0, (self.w - 1) as f32), y.clamp(0.0, (self.h - 1) as f32));
        let (ix, iy) = (x as usize, y as usize);
        let (jx, jy) = ((ix + 1).min(self.w - 1), (iy + 1).min(self.h - 1));
        let (kx, ky) = (x - ix as f32, y - iy as f32);
        std::array::from_fn(|c| {
            let top = self.moved[iy * self.w + ix][c] * (1.0 - kx) + self.moved[iy * self.w + jx][c] * kx;
            let bottom = self.moved[jy * self.w + ix][c] * (1.0 - kx) + self.moved[jy * self.w + jx][c] * kx;
            top * (1.0 - ky) + bottom * ky
        })
    }

    /// One press of the brush at `center`; `motion` is how far the pointer went.
    pub fn dab(&mut self, tool: Brush, center: (f32, f32), motion: (f32, f32), radius: f32, pressure: f32) -> Area {
        let strength = (pressure / 100.0).clamp(0.01, 1.0);
        let edge = |v: f32, size: usize| (v.max(0.0) as usize).min(size);
        let area = (edge(center.0 - radius, self.w), edge(center.1 - radius, self.h), edge(center.0 + radius + 1.0, self.w), edge(center.1 + radius + 1.0, self.h));
        // New values are worked out from the field as it was before this dab.
        let mut changes = Vec::new();
        for y in area.1..area.3 {
            for x in area.0..area.2 {
                let (dx, dy) = (x as f32 + 0.5 - center.0, y as f32 + 0.5 - center.1);
                let near = 1.0 - (dx * dx + dy * dy) / (radius * radius);
                if near <= 0.0 {
                    continue;
                }
                let i = y * self.w + x;
                let mut f = near * near * strength;
                if matches!(tool, Brush::Freeze | Brush::Thaw) {
                    let to = if tool == Brush::Freeze { 1.0 } else { 0.0 };
                    // The middle of the brush covers completely.
                    let cover = (near * 4.0).min(1.0);
                    self.frozen[i] += (to - self.frozen[i]) * cover;
                    continue;
                }
                f *= 1.0 - self.frozen[i];
                if f <= 0.0 {
                    continue;
                }
                // Where this pixel now looks, relative to itself.
                let step = match tool {
                    Brush::Forward => (-motion.0 * f, -motion.1 * f),
                    Brush::PushLeft => (-motion.1 * f, motion.0 * f),
                    Brush::Twirl => {
                        let (s, c) = (-0.35 * f).sin_cos();
                        (dx * c - dy * s - dx, dx * s + dy * c - dy)
                    }
                    Brush::Pucker => (dx * 0.25 * f, dy * 0.25 * f),
                    Brush::Bloat => (-dx * 0.25 * f, -dy * 0.25 * f),
                    _ => {
                        let keep = 1.0 - (near * strength).min(1.0) * 0.5;
                        changes.push((i, self.moved[i].map(|v| v * keep)));
                        continue;
                    }
                };
                let from = self.read(x as f32 + step.0, y as f32 + step.1);
                changes.push((i, [from[0] + step.0, from[1] + step.1]));
            }
        }
        for (i, value) in changes {
            self.moved[i] = value;
        }
        area
    }

    /// A stroke segment, as dabs a quarter of the radius apart.
    pub fn drag(&mut self, tool: Brush, from: (f32, f32), to: (f32, f32), radius: f32, pressure: f32) -> Area {
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let count = (dx.hypot(dy) / (radius / 4.0).max(1.0)).ceil().max(1.0);
        let mut touched = (self.w, self.h, 0, 0);
        for n in 1..=count as usize {
            let t = n as f32 / count;
            let a = self.dab(tool, (from.0 + dx * t, from.1 + dy * t), (dx / count, dy / count), radius, pressure);
            touched = (touched.0.min(a.0), touched.1.min(a.1), touched.2.max(a.2), touched.3.max(a.3));
        }
        touched
    }

    /// Redraws `area` of `out` from `src`; both have the field's size.
    pub fn render(&self, src: &Layer, out: &mut [u8], area: Area) {
        for y in area.1..area.3 {
            for x in area.0..area.2 {
                let i = y * self.w + x;
                let [mx, my] = self.moved[i];
                let color = if mx == 0.0 && my == 0.0 { src.get_pixel(x as u32, y as u32) } else { crate::warp::sample(src, x as f32 + 0.5 + mx, y as f32 + 0.5 + my) };
                out[i * 4..i * 4 + 4].copy_from_slice(&color);
            }
        }
    }
}

impl RustEngine {
    /// Applies Liquify strokes to the active layer as one undo step.
    pub fn liquify(&mut self, strokes: &[Stroke]) -> Result<()> {
        self.ensure_paintable()?;
        self.push_undo_snapshot("Liquify");
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        if let Some(layer) = active.current_layer_mut() {
            let src = layer.clone();
            let mut field = Field::new(layer.width as usize, layer.height as usize);
            for s in strokes {
                let mut last = None;
                for &(x, y) in &s.points {
                    let p = (x - src.x as f32, y - src.y as f32);
                    field.drag(s.tool, last.unwrap_or(p), p, s.radius, s.pressure);
                    last = Some(p);
                }
            }
            let all = (0, 0, field.w, field.h);
            field.render(&src, &mut layer.pixels, all);
            active.clip_to_selection(None);
            active.mark_dirty();
        }
        Ok(())
    }
}
