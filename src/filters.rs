//! Destructive pixel filters and canvas rotation and resizing. No GUI code.
use crate::canvas::Layer;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Filter {
    GaussianBlur(u32),
    BoxBlur(u32),
    UnsharpMask(u32),
    HighPass(u32),
    Median(u32),
    Mosaic(u32),
    AddNoise(u32),
    Emboss,
    FindEdges,
    Invert,
    Desaturate,
    AutoTone,
    AutoContrast,
}

impl Filter {
    pub fn label(self) -> &'static str {
        match self {
            Filter::GaussianBlur(_) => "Gaussian Blur",
            Filter::BoxBlur(_) => "Box Blur",
            Filter::UnsharpMask(_) => "Unsharp Mask",
            Filter::HighPass(_) => "High Pass",
            Filter::Median(_) => "Median",
            Filter::Mosaic(_) => "Mosaic",
            Filter::AddNoise(_) => "Add Noise",
            Filter::Emboss => "Emboss",
            Filter::FindEdges => "Find Edges",
            Filter::Invert => "Invert",
            Filter::Desaturate => "Desaturate",
            Filter::AutoTone => "Auto Tone",
            Filter::AutoContrast => "Auto Contrast",
        }
    }

    /// The single setting: its name, value and range. `None` when the filter has none.
    pub fn setting(self) -> Option<(&'static str, u32, u32, u32)> {
        match self {
            Filter::GaussianBlur(v) | Filter::BoxBlur(v) | Filter::HighPass(v) => Some(("Radius", v, 1, 100)),
            Filter::UnsharpMask(v) => Some(("Amount %", v, 1, 500)),
            Filter::Median(v) => Some(("Radius", v, 1, 8)),
            Filter::Mosaic(v) => Some(("Cell size", v, 2, 200)),
            Filter::AddNoise(v) => Some(("Amount", v, 1, 128)),
            _ => None,
        }
    }

    pub fn with_setting(self, v: u32) -> Self {
        match self {
            Filter::GaussianBlur(_) => Filter::GaussianBlur(v),
            Filter::BoxBlur(_) => Filter::BoxBlur(v),
            Filter::UnsharpMask(_) => Filter::UnsharpMask(v),
            Filter::HighPass(_) => Filter::HighPass(v),
            Filter::Median(_) => Filter::Median(v),
            Filter::Mosaic(_) => Filter::Mosaic(v),
            Filter::AddNoise(_) => Filter::AddNoise(v),
            other => other,
        }
    }

    /// Changes the colors of `layer`. Filters other than blur and mosaic keep its alpha.
    pub fn apply(self, layer: &mut Layer) {
        let (w, h) = (layer.width as usize, layer.height as usize);
        match self {
            Filter::BoxBlur(r) => layer.box_blur(r),
            // Three box passes are close to a Gaussian.
            Filter::GaussianBlur(r) => (0..3).for_each(|_| layer.box_blur(r.div_ceil(2))),
            Filter::UnsharpMask(amount) => {
                let soft = blurred(layer, 2);
                each_rgb(layer, |i, c, v| v + (v - f32::from(soft[i * 4 + c])) * amount as f32 / 100.0);
            }
            Filter::HighPass(r) => {
                let soft = blurred(layer, r);
                each_rgb(layer, |i, c, v| 128.0 + v - f32::from(soft[i * 4 + c]));
            }
            Filter::Median(r) => {
                let src = layer.pixels.clone();
                let r = r as usize;
                let mut window = Vec::new();
                each_rgb(layer, |i, c, _| {
                    let (x, y) = (i % w, i / w);
                    window.clear();
                    for yy in y.saturating_sub(r)..=(y + r).min(h - 1) {
                        for xx in x.saturating_sub(r)..=(x + r).min(w - 1) {
                            window.push(src[(yy * w + xx) * 4 + c]);
                        }
                    }
                    let mid = window.len() / 2;
                    f32::from(*window.select_nth_unstable(mid).1)
                });
            }
            Filter::Mosaic(cell) => {
                let cell = (cell as usize).max(1);
                for top in (0..h).step_by(cell) {
                    for left in (0..w).step_by(cell) {
                        let at: Vec<usize> = (top..(top + cell).min(h))
                            .flat_map(|y| (left..(left + cell).min(w)).map(move |x| (y * w + x) * 4))
                            .collect();
                        // Weighted by alpha, so that clear pixels do not darken the cell.
                        let mut sum = [0u64; 4];
                        for &i in &at {
                            let a = u64::from(layer.pixels[i + 3]);
                            for (c, total) in sum.iter_mut().take(3).enumerate() {
                                *total += u64::from(layer.pixels[i + c]) * a;
                            }
                            sum[3] += a;
                        }
                        let colour = |c: usize| (sum[c] / sum[3].max(1)) as u8;
                        let mean = [colour(0), colour(1), colour(2), (sum[3] / at.len() as u64) as u8];
                        for i in at {
                            layer.pixels[i..i + 4].copy_from_slice(&mean);
                        }
                    }
                }
            }
            Filter::AddNoise(amount) => {
                // Fixed seed: the preview and the applied result are the same.
                let mut state = 0x9E37_79B9u32;
                let mut noise = 0.0;
                each_rgb(layer, |_, c, v| {
                    if c == 0 {
                        state ^= state << 13;
                        state ^= state >> 17;
                        state ^= state << 5;
                        noise = (state % (2 * amount + 1)) as f32 - amount as f32;
                    }
                    v + noise
                });
            }
            Filter::Emboss | Filter::FindEdges => {
                let src = layer.pixels.clone();
                each_rgb(layer, |i, c, v| {
                    let (x, y) = (i % w, i / w);
                    let get = |x: usize, y: usize| f32::from(src[(y * w + x) * 4 + c]);
                    let (l, r) = (x.saturating_sub(1), (x + 1).min(w - 1));
                    let (u, d) = (y.saturating_sub(1), (y + 1).min(h - 1));
                    if self == Filter::Emboss {
                        128.0 + v - get(l, u)
                    } else {
                        255.0 - ((get(r, y) - get(l, y)).abs() + (get(x, d) - get(x, u)).abs())
                    }
                });
            }
            Filter::Invert => each_rgb(layer, |_, _, v| 255.0 - v),
            Filter::Desaturate => {
                for p in layer.pixels.chunks_exact_mut(4) {
                    let light = (u16::from(p[0].max(p[1]).max(p[2])) + u16::from(p[0].min(p[1]).min(p[2]))).div_ceil(2) as u8;
                    p[..3].fill(light);
                }
            }
            Filter::AutoTone | Filter::AutoContrast => {
                let mut low = [255u8; 3];
                let mut high = [0u8; 3];
                for p in layer.pixels.chunks_exact(4).filter(|p| p[3] > 0) {
                    for c in 0..3 {
                        low[c] = low[c].min(p[c]);
                        high[c] = high[c].max(p[c]);
                    }
                }
                if self == Filter::AutoContrast {
                    // One range for all channels keeps the color balance.
                    low = [low[0].min(low[1]).min(low[2]); 3];
                    high = [high[0].max(high[1]).max(high[2]); 3];
                }
                each_rgb(layer, |_, c, v| {
                    if high[c] <= low[c] {
                        v
                    } else {
                        (v - f32::from(low[c])) * 255.0 / f32::from(high[c] - low[c])
                    }
                });
            }
        }
    }
}

fn blurred(layer: &Layer, radius: u32) -> Vec<u8> {
    let mut copy = layer.clone();
    copy.box_blur(radius);
    copy.pixels
}

/// Replaces every color value with `f(pixel index, channel, value)`, clamped.
fn each_rgb(layer: &mut Layer, mut f: impl FnMut(usize, usize, f32) -> f32) {
    for (i, p) in layer.pixels.chunks_exact_mut(4).enumerate() {
        for (c, v) in p.iter_mut().take(3).enumerate() {
            *v = f(i, c, f32::from(*v)).round().clamp(0.0, 255.0) as u8;
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Turn {
    Clockwise,
    CounterClockwise,
    Half,
}

/// Turns `layer` with its canvas of size `(cw, ch)`.
pub fn rotate_layer(layer: &mut Layer, turn: Turn, (cw, ch): (u32, u32)) {
    let (w, h, x, y) = (layer.width, layer.height, layer.x, layer.y);
    let (nw, nh) = if turn == Turn::Half { (w, h) } else { (h, w) };
    let mut out = vec![0; layer.pixels.len()];
    for sy in 0..h {
        for sx in 0..w {
            let (dx, dy) = match turn {
                Turn::Clockwise => (h - 1 - sy, sx),
                Turn::CounterClockwise => (sy, w - 1 - sx),
                Turn::Half => (w - 1 - sx, h - 1 - sy),
            };
            let from = ((sy * w + sx) * 4) as usize;
            let to = ((dy * nw + dx) * 4) as usize;
            out[to..to + 4].copy_from_slice(&layer.pixels[from..from + 4]);
        }
    }
    (layer.x, layer.y) = match turn {
        Turn::Clockwise => (ch as i32 - y - h as i32, x),
        Turn::CounterClockwise => (y, cw as i32 - x - w as i32),
        Turn::Half => (cw as i32 - x - w as i32, ch as i32 - y - h as i32),
    };
    (layer.width, layer.height, layer.pixels) = (nw, nh, out);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layer(w: u32, h: u32, px: &[[u8; 4]]) -> Layer {
        let mut l = Layer::new_transparent("l".into(), "l".into(), w, h);
        l.pixels = px.concat();
        l
    }

    #[test]
    fn color_filters_give_exact_values_and_keep_alpha() {
        let two = [[50, 100, 150, 200], [100, 200, 200, 255]];
        let run = |f: Filter| {
            let mut l = layer(2, 1, &two);
            f.apply(&mut l);
            l.pixels
        };
        assert_eq!(run(Filter::Invert), [205, 155, 105, 200, 155, 55, 55, 255]);
        assert_eq!(run(Filter::Desaturate), [100, 100, 100, 200, 150, 150, 150, 255]);
        assert_eq!(run(Filter::AutoTone), [0, 0, 0, 200, 255, 255, 255, 255]);
        assert_eq!(run(Filter::AutoContrast), [0, 85, 170, 200, 85, 255, 255, 255]);
        assert_eq!(run(Filter::Mosaic(2))[..4], run(Filter::Mosaic(2))[4..]);
    }

    #[test]
    fn median_removes_a_single_speck() {
        let mut px = [[10, 10, 10, 255]; 9];
        px[4] = [250, 250, 250, 255];
        let mut l = layer(3, 3, &px);
        Filter::Median(1).apply(&mut l);
        assert_eq!(l.pixels[16], 10);
    }

    #[test]
    fn rotating_moves_pixels_and_offset() {
        let mut l = layer(2, 1, &[[1, 0, 0, 255], [2, 0, 0, 255]]);
        l.x = 3;
        rotate_layer(&mut l, Turn::Clockwise, (10, 20));
        assert_eq!((l.width, l.height, l.x, l.y), (1, 2, 19, 3));
        assert_eq!((l.pixels[0], l.pixels[4]), (1, 2));
        rotate_layer(&mut l, Turn::CounterClockwise, (20, 10));
        assert_eq!((l.width, l.height, l.x, l.y), (2, 1, 3, 0));
        assert_eq!((l.pixels[0], l.pixels[4]), (1, 2));
    }
}
