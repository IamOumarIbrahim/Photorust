//! Puppet Warp: pins are dragged and the picture bends to follow them, by
//! rigid moving least squares (Schaefer and others, 2006).
use crate::canvas::{Layer, MAX_CANVAS_DIM};
use crate::engine::RustEngine;
use crate::error::{PhotoRustError, Result};

/// Where a pin was put and where it is now, in canvas pixels.
pub type Pin = ([f32; 2], [f32; 2]);

/// Where the point `v` goes when each pin's first place moves to its second.
pub fn map(pins: &[Pin], v: [f32; 2]) -> [f32; 2] {
    let (mut total, mut p, mut q) = (0.0, [0.0; 2], [0.0; 2]);
    let weight = |from: [f32; 2]| 1.0 / ((from[0] - v[0]).powi(2) + (from[1] - v[1]).powi(2));
    for &(from, to) in pins {
        let w = weight(from);
        if !w.is_finite() {
            return to;
        }
        total += w;
        p = [p[0] + from[0] * w, p[1] + from[1] * w];
        q = [q[0] + to[0] * w, q[1] + to[1] * w];
    }
    if total <= 0.0 {
        return v;
    }
    let (p, q) = (p.map(|c| c / total), q.map(|c| c / total));
    // The turn that best matches the pins around their weighted middle.
    let (mut cos, mut sin) = (0.0, 0.0);
    for &(from, to) in pins {
        let w = weight(from);
        let (a, b) = ([from[0] - p[0], from[1] - p[1]], [to[0] - q[0], to[1] - q[1]]);
        cos += w * (a[0] * b[0] + a[1] * b[1]);
        sin += w * (a[0] * b[1] - a[1] * b[0]);
    }
    let length = cos.hypot(sin);
    let (cos, sin) = if length > 1e-9 { (cos / length, sin / length) } else { (1.0, 0.0) };
    let (x, y) = (v[0] - p[0], v[1] - p[1]);
    [q[0] + x * cos - y * sin, q[1] + x * sin + y * cos]
}

/// The pins the other way round, to find where a drawn point comes from.
pub fn reversed(pins: &[Pin]) -> Vec<Pin> {
    pins.iter().map(|&(a, b)| (b, a)).collect()
}

/// Draws `src` bent by the pins into `layer`, which covers the canvas and the
/// old picture.
pub fn warp(layer: &mut Layer, src: &Layer, pins: &[Pin], cw: u32, ch: u32) {
    /// The mapping is worked out on this grid and blended in between.
    const CELL: usize = 4;
    let back = reversed(pins);
    let (x0, y0) = (src.x.min(0), src.y.min(0));
    let w = ((src.x + src.width as i32).max(cw as i32) - x0) as usize;
    let h = ((src.y + src.height as i32).max(ch as i32) - y0) as usize;
    let (gw, gh) = (w / CELL + 2, h / CELL + 2);
    let grid: Vec<[f32; 2]> = (0..gw * gh).map(|i| map(&back, [(x0 + ((i % gw) * CELL) as i32) as f32, (y0 + ((i / gw) * CELL) as i32) as f32])).collect();
    (layer.x, layer.y, layer.width, layer.height) = (x0, y0, w as u32, h as u32);
    layer.pixels = vec![0; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let (cx, cy) = (x / CELL, y / CELL);
            let (kx, ky) = (((x % CELL) as f32 + 0.5) / CELL as f32, ((y % CELL) as f32 + 0.5) / CELL as f32);
            let at = |i: usize, j: usize| grid[j * gw + i];
            let (a, b, c, d) = (at(cx, cy), at(cx + 1, cy), at(cx, cy + 1), at(cx + 1, cy + 1));
            let from: [f32; 2] = std::array::from_fn(|k| (a[k] * (1.0 - kx) + b[k] * kx) * (1.0 - ky) + (c[k] * (1.0 - kx) + d[k] * kx) * ky);
            let (sx, sy) = (from[0] - src.x as f32, from[1] - src.y as f32);
            if sx >= 0.0 && sy >= 0.0 && sx < src.width as f32 && sy < src.height as f32 {
                layer.set_pixel(x as u32, y as u32, crate::warp::sample(src, sx, sy));
            }
        }
    }
}

impl RustEngine {
    pub fn puppet_warp(&mut self, pins: &[Pin]) -> Result<()> {
        let limit = MAX_CANVAS_DIM as f32;
        if pins.is_empty() || pins.len() > 100 || pins.iter().any(|(a, b)| a.iter().chain(b).any(|v| !v.is_finite() || v.abs() > limit)) {
            return Err(PhotoRustError::Io(std::io::Error::other("Puppet Warp needs 1 to 100 pins near the canvas")));
        }
        self.ensure_unlocked()?;
        self.ensure_paintable()?;
        self.push_undo_snapshot("Puppet Warp");
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        let (cw, ch) = (active.meta.width, active.meta.height);
        if let Some(layer) = active.current_layer_mut() {
            let src = layer.clone();
            warp(layer, &src, pins, cw, ch);
            active.mark_dirty();
        }
        Ok(())
    }
}
