//! Lens Blur, Lens Correction, the Distort filters and Clouds.
use crate::canvas::Layer;

/// The average over a disc, from running sums along each row.
pub(crate) fn lens_blur(layer: &mut Layer, r: i32) {
    let (w, h) = (layer.width as i32, layer.height as i32);
    let stride = w as usize + 1;
    // Colour weighted by alpha, then alpha.
    let mut sums = vec![[0u64; 4]; stride * h as usize];
    for y in 0..h as usize {
        for x in 0..w as usize {
            let p = &layer.pixels[(y * w as usize + x) * 4..][..4];
            let a = u64::from(p[3]);
            let before = sums[y * stride + x];
            sums[y * stride + x + 1] = std::array::from_fn(|c| before[c] + if c < 3 { u64::from(p[c]) * a } else { a });
        }
    }
    let half: Vec<i32> = (-r..=r).map(|dy| f64::from(r * r - dy * dy).sqrt() as i32).collect();
    for (i, out) in layer.pixels.chunks_exact_mut(4).enumerate() {
        let (x, y) = (i as i32 % w, i as i32 / w);
        let (mut total, mut count) = ([0u64; 4], 0u64);
        for dy in (-r).max(-y)..=r.min(h - 1 - y) {
            let reach = half[(dy + r) as usize];
            let (from, to) = ((x - reach).max(0) as usize, (x + reach).min(w - 1) as usize + 1);
            let row = (y + dy) as usize * stride;
            total = std::array::from_fn(|c| total[c] + sums[row + to][c] - sums[row + from][c]);
            count += (to - from) as u64;
        }
        if total[3] > 0 {
            (0..3).for_each(|c| out[c] = ((total[c] + total[3] / 2) / total[3]) as u8);
        }
        out[3] = ((total[3] + count / 2) / count) as u8;
    }
}

/// Each pixel takes the color found at `from`, relative to the middle.
fn remap(layer: &mut Layer, from: impl Fn(f32, f32) -> (f32, f32)) {
    let source = layer.clone();
    let (w, h) = (layer.width, layer.height);
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
    for y in 0..h {
        for x in 0..w {
            let (dx, dy) = from(x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
            // The edge repeats outside the layer.
            let sx = (cx + dx).clamp(0.5, w as f32 - 0.5);
            let sy = (cy + dy).clamp(0.5, h as f32 - 0.5);
            layer.set_pixel(x, y, crate::warp::sample(&source, sx, sy));
        }
    }
}

/// Turns the middle by `degrees`, less and less out to the largest circle.
pub(crate) fn twirl(layer: &mut Layer, degrees: f32) {
    let radius = layer.width.min(layer.height) as f32 / 2.0;
    remap(layer, |x, y| {
        let t = x.hypot(y) / radius;
        if t >= 1.0 {
            return (x, y);
        }
        let (sin, cos) = (degrees.to_radians() * (1.0 - t) * (1.0 - t)).sin_cos();
        (x * cos - y * sin, x * sin + y * cos)
    });
}

/// Pulls the picture in (positive) or bulges it out (negative), -100 to 100.
pub(crate) fn pinch(layer: &mut Layer, amount: f32) {
    let radius = layer.width.min(layer.height) as f32 / 2.0;
    let power = 2.0_f32.powf(-amount / 100.0);
    remap(layer, |x, y| {
        let t = x.hypot(y) / radius;
        if t <= 0.0 || t >= 1.0 {
            return (x, y);
        }
        let k = t.powf(power) / t;
        (x * k, y * k)
    });
}

/// Waves of `amount` pixels, one every `size` pixels, both ways.
pub(crate) fn ripple(layer: &mut Layer, amount: f32, size: f32) {
    let (cx, cy) = (layer.width as f32 / 2.0, layer.height as f32 / 2.0);
    let wave = |v: f32| amount * (v / size * std::f32::consts::TAU).sin();
    remap(layer, |x, y| (x + wave(y + cy), y + wave(x + cx)));
}

/// Straightens barrel (positive) or pincushion (negative) bending, then darkens
/// or lightens the corners. Both from -100 to 100.
pub(crate) fn lens_correction(layer: &mut Layer, distortion: f32, vignette: f32) {
    let corner = (layer.width as f32 / 2.0).hypot(layer.height as f32 / 2.0);
    if distortion != 0.0 {
        let k = distortion / 100.0 * 0.3;
        remap(layer, |x, y| {
            let t = x.hypot(y) / corner;
            let s = 1.0 - k + k * t * t;
            (x * s, y * s)
        });
    }
    let (w, h) = (layer.width as usize, layer.height as f32);
    for (i, p) in layer.pixels.chunks_exact_mut(4).enumerate() {
        let (x, y) = ((i % w) as f32 + 0.5 - w as f32 / 2.0, (i / w) as f32 + 0.5 - h / 2.0);
        let t = x.hypot(y) / corner;
        let light = 1.0 + vignette / 100.0 * t * t;
        p[..3].iter_mut().for_each(|c| *c = (f32::from(*c) * light).round().clamp(0.0, 255.0) as u8);
    }
}

/// Soft random clouds between two colors. The same size gives the same clouds.
pub(crate) fn clouds(layer: &mut Layer, a: [u8; 3], b: [u8; 3]) {
    let value = |x: i32, y: i32, octave: u32| {
        let mut n = (x as u32).wrapping_mul(374_761_393) ^ (y as u32).wrapping_mul(668_265_263) ^ octave.wrapping_mul(2_246_822_519);
        n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
        ((n ^ (n >> 16)) & 0xFFFF) as f32 / 65535.0
    };
    let smooth = |t: f32| t * t * (3.0 - 2.0 * t);
    let w = layer.width as usize;
    for (i, p) in layer.pixels.chunks_exact_mut(4).enumerate() {
        let (x, y) = ((i % w) as f32, (i / w) as f32);
        let (mut sum, mut total) = (0.0, 0.0);
        for octave in 0..6 {
            let cell = (128 >> octave) as f32;
            let (gx, gy) = (x / cell, y / cell);
            let (ix, iy) = (gx.floor() as i32, gy.floor() as i32);
            let (kx, ky) = (smooth(gx - ix as f32), smooth(gy - iy as f32));
            let top = value(ix, iy, octave) * (1.0 - kx) + value(ix + 1, iy, octave) * kx;
            let bottom = value(ix, iy + 1, octave) * (1.0 - kx) + value(ix + 1, iy + 1, octave) * kx;
            let weight = 1.0 / (1 << octave) as f32;
            sum += (top * (1.0 - ky) + bottom * ky) * weight;
            total += weight;
        }
        let t = sum / total;
        (0..3).for_each(|c| p[c] = (f32::from(a[c]) * (1.0 - t) + f32::from(b[c]) * t).round() as u8);
        p[3] = 255;
    }
}
