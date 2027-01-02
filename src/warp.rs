//! Warp: a layer's picture bent by a 4 by 4 mesh of Bezier control points.
use crate::canvas::{Layer, MAX_CANVAS_DIM};

/// Control points in canvas coordinates, row by row from the top left.
pub type Mesh = [[f32; 2]; 16];

/// The mesh that changes nothing for a picture in this rectangle.
pub fn flat((x0, y0, x1, y1): (f32, f32, f32, f32)) -> Mesh {
    std::array::from_fn(|i| [x0 + (x1 - x0) * (i % 4) as f32 / 3.0, y0 + (y1 - y0) * (i / 4) as f32 / 3.0])
}

/// Where the surface puts the point at `u`, `v` (both 0 to 1).
pub fn at(mesh: &Mesh, u: f32, v: f32) -> [f32; 2] {
    let weights = |t: f32| {
        let s = 1.0 - t;
        [s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t]
    };
    let (wu, wv) = (weights(u), weights(v));
    let mut p = [0.0; 2];
    for (i, point) in mesh.iter().enumerate() {
        let w = wu[i % 4] * wv[i / 4];
        p = [p[0] + point[0] * w, p[1] + point[1] * w];
    }
    p
}

/// Bilinear sample at layer pixel coordinates, weighing colour by alpha.
pub(crate) fn sample(src: &Layer, x: f32, y: f32) -> [u8; 4] {
    let (x, y) = (x - 0.5, y - 0.5);
    let (fx, fy) = (x - x.floor(), y - y.floor());
    let mut sum = [0.0f32; 4];
    for (dx, dy, w) in [(0, 0, (1.0 - fx) * (1.0 - fy)), (1, 0, fx * (1.0 - fy)), (0, 1, (1.0 - fx) * fy), (1, 1, fx * fy)] {
        let (px, py) = (x.floor() as i32 + dx, y.floor() as i32 + dy);
        if px < 0 || py < 0 {
            continue;
        }
        let c = src.get_pixel(px as u32, py as u32);
        let a = f32::from(c[3]) * w;
        sum = [sum[0] + f32::from(c[0]) * a, sum[1] + f32::from(c[1]) * a, sum[2] + f32::from(c[2]) * a, sum[3] + a];
    }
    if sum[3] <= 0.0 {
        return [0; 4];
    }
    [sum[0] / sum[3], sum[1] / sum[3], sum[2] / sum[3], sum[3]].map(|v| v.round().clamp(0.0, 255.0) as u8)
}

/// Draws `src`, whose picture fills `from`, into `layer` along the mesh. The
/// result covers the canvas and the whole bent picture.
pub fn warp(layer: &mut Layer, src: &Layer, from: (f32, f32, f32, f32), mesh: &Mesh, cw: u32, ch: u32) {
    const CELLS: usize = 32;
    // Keeps the buffer a sane size however far a point was dragged.
    let limit = MAX_CANVAS_DIM as f32;
    let mesh = &mesh.map(|p| p.map(|v| v.clamp(-limit, limit)));
    // The surface stays inside the hull of its control points.
    let low = |k: usize| mesh.iter().fold(0.0f32, |m, p| m.min(p[k])).floor() as i32;
    let high = |k: usize, size: u32| mesh.iter().fold(size as f32, |m, p| m.max(p[k])).ceil() as i32;
    let (x0, y0) = (low(0), low(1));
    let (w, h) = ((high(0, cw) - x0) as u32, (high(1, ch) - y0) as u32);
    (layer.x, layer.y, layer.width, layer.height) = (x0, y0, w, h);
    layer.pixels = vec![0; w as usize * h as usize * 4];
    let vertex = |i: usize, j: usize| {
        let (u, v) = (i as f32 / CELLS as f32, j as f32 / CELLS as f32);
        let source = [from.0 + (from.2 - from.0) * u - src.x as f32, from.1 + (from.3 - from.1) * v - src.y as f32];
        (at(mesh, u, v), source)
    };
    for j in 0..CELLS {
        for i in 0..CELLS {
            let quad = [vertex(i, j), vertex(i + 1, j), vertex(i + 1, j + 1), vertex(i, j + 1)];
            for [a, b, c] in [[quad[0], quad[1], quad[2]], [quad[0], quad[2], quad[3]]] {
                let cross = |p: [f32; 2], q: [f32; 2], r: [f32; 2]| (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]);
                let area = cross(a.0, b.0, c.0);
                if area.abs() < 1e-6 {
                    continue;
                }
                let range = |k: usize| {
                    let (lo, hi) = (a.0[k].min(b.0[k]).min(c.0[k]), a.0[k].max(b.0[k]).max(c.0[k]));
                    lo.floor() as i32..hi.ceil() as i32
                };
                for y in range(1) {
                    for x in range(0) {
                        let p = [x as f32 + 0.5, y as f32 + 0.5];
                        let weights = [cross(b.0, c.0, p) / area, cross(c.0, a.0, p) / area, cross(a.0, b.0, p) / area];
                        if weights.iter().any(|w| *w < -1e-4) {
                            continue;
                        }
                        let read = |k: usize| weights[0] * a.1[k] + weights[1] * b.1[k] + weights[2] * c.1[k];
                        let colour = sample(src, read(0), read(1));
                        if colour[3] > 0 {
                            layer.set_pixel((x - x0) as u32, (y - y0) as u32, colour);
                        }
                    }
                }
            }
        }
    }
}
