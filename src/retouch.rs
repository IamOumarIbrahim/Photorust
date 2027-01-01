//! Clone stamp, object removal and text drawing. No GUI code.
use ab_glyph::{Font, FontRef, ScaleFont};

use crate::canvas::Layer;

pub const UI_FONT: &[u8] = include_bytes!("../assets/fonts/SourceSans3-Regular.ttf");

/// Copies a round dab from `source` into `layer`. `centre` is in layer pixels and
/// each pixel is read from `offset` away.
pub fn clone_dab(layer: &mut Layer, source: &Layer, centre: (f32, f32), offset: (i32, i32), radius: f32, hardness: f32) {
    let r = radius.max(0.5);
    let (x0, y0) = ((centre.0 - r).floor().max(0.0) as u32, (centre.1 - r).floor().max(0.0) as u32);
    let x1 = ((centre.0 + r).ceil().max(0.0) as u32).min(layer.width);
    let y1 = ((centre.1 + r).ceil().max(0.0) as u32).min(layer.height);
    for y in y0..y1 {
        for x in x0..x1 {
            let d = (x as f32 + 0.5 - centre.0).hypot(y as f32 + 0.5 - centre.1) / r;
            let (sx, sy) = (x as i32 + offset.0, y as i32 + offset.1);
            if d > 1.0 || sx < 0 || sy < 0 || sx as u32 >= source.width || sy as u32 >= source.height {
                continue;
            }
            let cover = ((1.0 - d) / (1.0 - hardness).max(0.01)).min(1.0);
            let (from, mut to) = (source.get_pixel(sx as u32, sy as u32), layer.get_pixel(x, y));
            for c in 0..4 {
                to[c] = (f32::from(to[c]) + (f32::from(from[c]) - f32::from(to[c])) * cover).round() as u8;
            }
            layer.set_pixel(x, y, to);
        }
    }
}

const PATCH: i32 = 3;

/// Fills the pixels marked in `hole` (one flag per layer pixel) from the surroundings:
/// working inwards, each takes the center of the nearby patch that matches best.
pub fn remove(layer: &mut Layer, hole: &[bool]) {
    let (w, h) = (layer.width as i32, layer.height as i32);
    if hole.len() != (w * h) as usize {
        return;
    }
    let mut unknown = hole.to_vec();
    let total = unknown.iter().filter(|u| **u).count();
    let step = if total > 4000 { 3 } else { 1 };
    let inside = |x: i32, y: i32| x >= 0 && y >= 0 && x < w && y < h;
    let index = |x: i32, y: i32| (y * w + x) as usize;
    loop {
        let rim: Vec<(i32, i32)> = (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .filter(|&(x, y)| {
                unknown[index(x, y)] && [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|&(dx, dy)| inside(x + dx, y + dy) && !unknown[index(x + dx, y + dy)])
            })
            .collect();
        if rim.is_empty() {
            return;
        }
        for (x, y) in rim {
            let mut best = (u64::MAX, None);
            for cy in ((y - 40).max(0)..(y + 40).min(h)).step_by(step) {
                for cx in ((x - 40).max(0)..(x + 40).min(w)).step_by(step) {
                    // Copy only from pixels that were never part of the hole.
                    if hole[index(cx, cy)] {
                        continue;
                    }
                    let (mut sum, mut count) = (0u64, 0u64);
                    for dy in -PATCH..=PATCH {
                        for dx in -PATCH..=PATCH {
                            if !inside(x + dx, y + dy) || !inside(cx + dx, cy + dy) || unknown[index(x + dx, y + dy)] {
                                continue;
                            }
                            let (a, b) = (index(x + dx, y + dy) * 4, index(cx + dx, cy + dy) * 4);
                            sum += (0..4).map(|c| u64::from(layer.pixels[a + c].abs_diff(layer.pixels[b + c])).pow(2)).sum::<u64>();
                            count += 1;
                        }
                    }
                    let score = (sum * 64).checked_div(count).unwrap_or(u64::MAX);
                    if score < best.0 {
                        best = (score, Some((cx, cy)));
                    }
                }
            }
            if let Some((cx, cy)) = best.1 {
                let value = layer.get_pixel(cx as u32, cy as u32);
                layer.set_pixel(x as u32, y as u32, value);
            }
            // A pixel with no source within reach is left as it was, so the loop ends.
            unknown[index(x, y)] = false;
        }
    }
}

/// Draws `text` onto `layer` with its top left corner at `(left, top)`.
pub fn draw_text(layer: &mut Layer, text: &str, size: f32, colour: [u8; 4], (left, top): (f32, f32)) {
    let Ok(font) = FontRef::try_from_slice(UI_FONT) else {
        return;
    };
    let font = font.as_scaled(size);
    let (width, height) = (layer.width, layer.height);
    for (row, line) in text.lines().enumerate() {
        let mut x = left;
        let baseline = top + font.ascent() + row as f32 * (font.height() + font.line_gap());
        let mut previous = None;
        for ch in line.chars() {
            let id = font.glyph_id(ch);
            x += previous.map_or(0.0, |p| font.kern(p, id));
            previous = Some(id);
            let glyph = id.with_scale_and_position(size, ab_glyph::point(x, baseline));
            x += font.h_advance(id);
            let Some(outline) = font.outline_glyph(glyph) else {
                continue;
            };
            let bounds = outline.px_bounds();
            outline.draw(|gx, gy, cover| {
                let (px, py) = (bounds.min.x as i32 + gx as i32, bounds.min.y as i32 + gy as i32);
                let alpha = (cover.clamp(0.0, 1.0) * f32::from(colour[3])).round() as u8;
                if px >= 0 && py >= 0 && (px as u32) < width && (py as u32) < height && alpha > layer.get_pixel(px as u32, py as u32)[3] {
                    layer.set_pixel(px as u32, py as u32, [colour[0], colour[1], colour[2], alpha]);
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removing_a_blot_restores_the_plain_background() {
        let mut layer = Layer::new_filled("l".into(), "l".into(), 30, 30, [40, 90, 160, 255]);
        let mut hole = vec![false; 900];
        for y in 10..16 {
            for x in 10..16 {
                layer.set_pixel(x, y, [255, 0, 0, 255]);
                hole[(y * 30 + x) as usize] = true;
            }
        }
        remove(&mut layer, &hole);
        assert!(layer.pixels.chunks_exact(4).all(|p| p == [40, 90, 160, 255]));
    }

    #[test]
    fn clone_and_text_change_only_their_own_pixels() {
        let mut source = Layer::new_transparent("s".into(), "s".into(), 20, 20);
        source.set_pixel(2, 2, [9, 8, 7, 255]);
        let mut layer = source.clone();
        clone_dab(&mut layer, &source, (10.5, 10.5), (-8, -8), 0.5, 1.0);
        assert_eq!(layer.get_pixel(10, 10), [9, 8, 7, 255]);
        let mut page = Layer::new_transparent("t".into(), "t".into(), 60, 40);
        draw_text(&mut page, "I", 30.0, [255, 0, 0, 255], (5.0, 2.0));
        // Anti-aliasing leaves a thin stroke just short of fully opaque.
        assert!(page.pixels.chunks_exact(4).any(|p| p[..3] == [255, 0, 0] && p[3] > 200));
        assert_eq!(page.get_pixel(50, 20), [0; 4]);
    }
}
