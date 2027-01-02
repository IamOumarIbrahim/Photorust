//! Edit > Transform > Skew, Distort and Perspective: a layer's picture mapped
//! onto four corners.
use crate::canvas::{Layer, MAX_CANVAS_DIM};
use crate::engine::RustEngine;
use crate::error::{PhotoRustError, Result};
use crate::perspective::{convex, project};

/// Top left, top right, bottom right, bottom left, in canvas coordinates.
pub type Quad = [(f32, f32); 4];

/// Whether a picture can be mapped onto these corners.
pub fn usable(quad: &Quad) -> bool {
    convex(quad) && quad.iter().all(|p| p.0.abs() <= MAX_CANVAS_DIM as f32 && p.1.abs() <= MAX_CANVAS_DIM as f32)
}

/// The corners of a rectangle.
pub fn corners((x0, y0, x1, y1): (f32, f32, f32, f32)) -> Quad {
    [(x0, y0), (x1, y0), (x1, y1), (x0, y1)]
}

/// Draws `src`, whose picture fills `from`, into `layer` between the corners.
pub fn distort(layer: &mut Layer, src: &Layer, from: (f32, f32, f32, f32), quad: &Quad, cw: u32, ch: u32) {
    // The matrix of `project`, then its inverse, to look up each pixel's origin.
    let [p0, p1, _, p3] = *quad;
    let far = project(quad, 1.0, 1.0);
    let (dx1, dx2, dx3) = (p1.0 - far.0, p3.0 - far.0, p0.0 - p1.0 + far.0 - p3.0);
    let (dy1, dy2, dy3) = (p1.1 - far.1, p3.1 - far.1, p0.1 - p1.1 + far.1 - p3.1);
    let den = dx1 * dy2 - dx2 * dy1;
    let (g, h) = ((dx3 * dy2 - dx2 * dy3) / den, (dx1 * dy3 - dx3 * dy1) / den);
    let (a, b, c) = (p1.0 - p0.0 + g * p1.0, p3.0 - p0.0 + h * p3.0, p0.0);
    let (d, e, f) = (p1.1 - p0.1 + g * p1.1, p3.1 - p0.1 + h * p3.1, p0.1);
    let inverse = [[e - f * h, c * h - b, b * f - c * e], [f * g - d, a - c * g, c * d - a * f], [d * h - e * g, b * g - a * h, a * e - b * d]];
    let low = |k: fn(&(f32, f32)) -> f32| quad.iter().map(k).fold(0.0f32, f32::min).floor() as i32;
    let high = |k: fn(&(f32, f32)) -> f32, size: u32| quad.iter().map(k).fold(size as f32, f32::max).ceil() as i32;
    let (x0, y0) = (low(|p| p.0), low(|p| p.1));
    let (w, ht) = ((high(|p| p.0, cw) - x0) as u32, (high(|p| p.1, ch) - y0) as u32);
    (layer.x, layer.y, layer.width, layer.height) = (x0, y0, w, ht);
    layer.pixels = vec![0; w as usize * ht as usize * 4];
    for y in 0..ht {
        for x in 0..w {
            let origin = |dx: f32, dy: f32| {
                let (px, py) = (x0 as f32 + x as f32 + dx, y0 as f32 + y as f32 + dy);
                let [u, v, s] = inverse.map(|r| r[0] * px + r[1] * py + r[2]);
                (u / s, v / s)
            };
            // The edge is as smooth as the share of the pixel that the shape covers.
            let covered = (0..16)
                .filter(|k| {
                    let (u, v) = origin((k % 4) as f32 / 4.0 + 0.125, (k / 4) as f32 / 4.0 + 0.125);
                    (0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v)
                })
                .count();
            if covered == 0 {
                continue;
            }
            // Colour comes from inside the picture only, never from beyond its edge.
            let (u, v) = origin(0.5, 0.5);
            let sx = (from.0 + (from.2 - from.0) * u).clamp(from.0 + 0.5, (from.2 - 0.5).max(from.0 + 0.5));
            let sy = (from.1 + (from.3 - from.1) * v).clamp(from.1 + 0.5, (from.3 - 0.5).max(from.1 + 0.5));
            let mut colour = crate::warp::sample(src, sx - src.x as f32, sy - src.y as f32);
            colour[3] = (usize::from(colour[3]) * covered / 16) as u8;
            if colour[3] > 0 {
                layer.set_pixel(x, y, colour);
            }
        }
    }
}

impl RustEngine {
    /// Maps the active layer's picture onto the corners.
    pub fn distort_layer(&mut self, quad: &Quad) -> Result<()> {
        if !usable(quad) {
            return Err(PhotoRustError::Io(std::io::Error::other("The corners must go clockwise from the top left without crossing")));
        }
        self.ensure_unlocked()?;
        self.ensure_paintable()?;
        self.push_undo_snapshot("Distort");
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        let (cw, ch) = (active.meta.width, active.meta.height);
        if let Some(layer) = active.current_layer_mut() {
            let (src, bounds) = (layer.clone(), layer.content_bounds());
            distort(layer, &src, bounds, quad, cw, ch);
            active.mark_dirty();
        }
        Ok(())
    }
}
