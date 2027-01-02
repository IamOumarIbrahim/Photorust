//! Perspective Crop: four corners become the corners of a straight picture.
use crate::engine::RustEngine;
use crate::error::{PhotoRustError, Result};

/// `corners` run top left, top right, bottom right, bottom left.
pub(crate) fn convex(c: &[(f32, f32); 4]) -> bool {
    (0..4).all(|i| {
        let (a, b, d) = (c[i], c[(i + 1) % 4], c[(i + 2) % 4]);
        (b.0 - a.0) * (d.1 - b.1) - (b.1 - a.1) * (d.0 - b.0) > 0.0
    })
}

/// Where the point `(u, v)` of the unit square lands inside the corners.
pub fn project(c: &[(f32, f32); 4], u: f32, v: f32) -> (f32, f32) {
    let [(x0, y0), (x1, y1), (x2, y2), (x3, y3)] = *c;
    let (dx1, dx2, dx3) = (x1 - x2, x3 - x2, x0 - x1 + x2 - x3);
    let (dy1, dy2, dy3) = (y1 - y2, y3 - y2, y0 - y1 + y2 - y3);
    let den = dx1 * dy2 - dx2 * dy1;
    let (g, h) = ((dx3 * dy2 - dx2 * dy3) / den, (dx1 * dy3 - dx3 * dy1) / den);
    let w = g * u + h * v + 1.0;
    (((x1 - x0 + g * x1) * u + (x3 - x0 + h * x3) * v + x0) / w, ((y1 - y0 + g * y1) * u + (y3 - y0 + h * y3) * v + y0) / w)
}

impl RustEngine {
    /// Straightens the area between the corners and makes it the whole canvas.
    /// Only plain pixel layers can be bent this way.
    pub fn perspective_crop(&mut self, corners: [(f32, f32); 4]) -> Result<()> {
        let bad = |m: &str| PhotoRustError::Io(std::io::Error::other(m.to_string()));
        if !convex(&corners) {
            return Err(bad("The corners must go clockwise from the top left without crossing"));
        }
        let side = |a: usize, b: usize| (corners[a].0 - corners[b].0).hypot(corners[a].1 - corners[b].1);
        let (width, height) = (side(0, 1).max(side(3, 2)).round() as u32, side(0, 3).max(side(1, 2)).round() as u32);
        if !(1..=16384).contains(&width) || !(1..=16384).contains(&height) {
            return Err(PhotoRustError::InvalidCanvasSize { width, height });
        }
        let active = self.active.as_ref().ok_or(PhotoRustError::NoActiveProject)?;
        if active.layers.iter().any(|l| l.mask.is_some() || l.text.is_some() || l.adjustment.is_some() || l.group) {
            return Err(bad("Flatten the picture first: masks, type, groups and adjustments cannot be bent"));
        }
        self.push_undo_snapshot("Perspective Crop");
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        for layer in &mut active.layers {
            let old = layer.clone();
            let get = |x: i32, y: i32| {
                // The edge pixel repeats just past the border, so edges stay solid.
                let (x, y) = ((x - old.x).clamp(0, old.width as i32 - 1), (y - old.y).clamp(0, old.height as i32 - 1));
                old.get_pixel(x as u32, y as u32)
            };
            (layer.x, layer.y, layer.width, layer.height) = (0, 0, width, height);
            layer.pixels = vec![0; width as usize * height as usize * 4];
            for y in 0..height {
                for x in 0..width {
                    let (sx, sy) = project(&corners, (x as f32 + 0.5) / width as f32, (y as f32 + 0.5) / height as f32);
                    if sx < old.x as f32 || sy < old.y as f32 || sx >= (old.x + old.width as i32) as f32 || sy >= (old.y + old.height as i32) as f32 {
                        continue;
                    }
                    let (fx, fy) = (sx - 0.5, sy - 0.5);
                    let (ix, iy) = (fx.floor() as i32, fy.floor() as i32);
                    let (kx, ky) = (fx - ix as f32, fy - iy as f32);
                    let (a, b, c, d) = (get(ix, iy), get(ix + 1, iy), get(ix, iy + 1), get(ix + 1, iy + 1));
                    let mix = std::array::from_fn(|i| {
                        let top = f32::from(a[i]) * (1.0 - kx) + f32::from(b[i]) * kx;
                        let bottom = f32::from(c[i]) * (1.0 - kx) + f32::from(d[i]) * kx;
                        (top * (1.0 - ky) + bottom * ky).round() as u8
                    });
                    layer.set_pixel(x, y, mix);
                }
            }
        }
        (active.meta.width, active.meta.height) = (width, height);
        active.channels.clear();
        active.guides.clear();
        active.selection = None;
        active.mark_dirty();
        Ok(())
    }
}
