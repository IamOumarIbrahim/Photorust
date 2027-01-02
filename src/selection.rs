//! Building selections: combining, feathering, lasso outlines and the magic wand.
use std::sync::Arc;

use crate::canvas::{Layer, Selection};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Combine {
    #[default]
    New,
    Add,
    Subtract,
    Intersect,
}

/// Turns a canvas-sized coverage mask into a selection trimmed to what it covers.
pub fn from_mask(mask: &[u8], w: usize, h: usize) -> Option<Selection> {
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for (i, _) in mask.iter().enumerate().filter(|(_, v)| **v > 0) {
        let (x, y) = (i % w, i / w);
        (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
    }
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let mut data = Vec::with_capacity((x1 - x0) * (y1 - y0));
    for y in y0..y1 {
        data.extend_from_slice(&mask[y * w + x0..y * w + x1]);
    }
    let mut s = Selection::shape(x0 as i32, y0 as i32, x1 as i32, y1 as i32, false);
    s.mask = Some(Arc::new(data));
    Some(s)
}

fn to_mask(s: Option<&Selection>, w: usize, h: usize) -> Vec<u8> {
    let Some(s) = s else {
        return vec![0; w * h];
    };
    (0..w * h).map(|i| s.coverage((i % w) as i32, (i / w) as i32)).collect()
}

/// Joins `new` onto `old` on a canvas of `w` by `h`.
pub fn combine(old: Option<&Selection>, new: Option<Selection>, how: Combine, (w, h): (usize, usize)) -> Option<Selection> {
    if how == Combine::New || (old.is_none() && how == Combine::Add) {
        return new;
    }
    let mut out = to_mask(old, w, h);
    for (a, b) in out.iter_mut().zip(to_mask(new.as_ref(), w, h)) {
        *a = match how {
            Combine::Add => (*a).max(b),
            Combine::Subtract => (*a).min(255 - b),
            Combine::Intersect | Combine::New => (*a).min(b),
        };
    }
    from_mask(&out, w, h)
}

/// Softens the edge of a selection over about `radius` pixels.
pub fn feather(s: Selection, radius: u32, (w, h): (usize, usize)) -> Option<Selection> {
    if radius == 0 {
        return Some(s);
    }
    let mut layer = Layer::new_transparent(String::new(), String::new(), w as u32, h as u32);
    for (p, v) in layer.pixels.chunks_exact_mut(4).zip(to_mask(Some(&s), w, h)) {
        p.copy_from_slice(&[v, v, v, 255]);
    }
    for _ in 0..3 {
        layer.box_blur(radius.div_ceil(2));
    }
    let mask: Vec<u8> = layer.pixels.chunks_exact(4).map(|p| p[0]).collect();
    from_mask(&mask, w, h)
}

/// The pixels whose centers lie inside the closed outline (even-odd rule).
pub fn polygon(points: &[(f32, f32)], (w, h): (usize, usize)) -> Option<Selection> {
    if points.len() < 3 {
        return None;
    }
    let mut mask = vec![0; w * h];
    for y in 0..h {
        let cy = y as f32 + 0.5;
        let mut hits: Vec<f32> = (0..points.len())
            .filter_map(|i| {
                let (a, b) = (points[i], points[(i + 1) % points.len()]);
                ((a.1 <= cy) != (b.1 <= cy)).then(|| a.0 + (cy - a.1) / (b.1 - a.1) * (b.0 - a.0))
            })
            .collect();
        hits.sort_by(f32::total_cmp);
        for span in hits.chunks_exact(2) {
            let from = (span[0] - 0.5).ceil().max(0.0) as usize;
            let to = ((span[1] - 0.5).ceil().max(0.0) as usize).min(w);
            if from < to {
                mask[y * w + from..y * w + to].fill(255);
            }
        }
    }
    from_mask(&mask, w, h)
}

/// The connected pixels of `layer` within `tolerance` of the color at canvas point `(x, y)`.
pub fn wand(layer: &Layer, (x, y): (i32, i32), tolerance: u8, (w, h): (usize, usize)) -> Option<Selection> {
    if x < 0 || y < 0 || x as usize >= w || y as usize >= h {
        return None;
    }
    let colour = |x: usize, y: usize| {
        let (lx, ly) = (x as i32 - layer.x, y as i32 - layer.y);
        if lx < 0 || ly < 0 || lx as u32 >= layer.width || ly as u32 >= layer.height {
            [0; 4]
        } else {
            layer.get_pixel(lx as u32, ly as u32)
        }
    };
    let seed = colour(x as usize, y as usize);
    let like = |p: [u8; 4]| p.iter().zip(seed).all(|(a, b)| a.abs_diff(b) <= tolerance);
    let mut mask = vec![0; w * h];
    let mut todo = vec![(x as usize, y as usize)];
    while let Some((x, y)) = todo.pop() {
        if mask[y * w + x] != 0 || !like(colour(x, y)) {
            continue;
        }
        mask[y * w + x] = 255;
        if x > 0 {
            todo.push((x - 1, y));
        }
        if y > 0 {
            todo.push((x, y - 1));
        }
        if x + 1 < w {
            todo.push((x + 1, y));
        }
        if y + 1 < h {
            todo.push((x, y + 1));
        }
    }
    from_mask(&mask, w, h)
}

/// Everything not joined to the canvas edge by colors close to the edge's average. It
/// works for a subject in front of a fairly plain background.
pub fn subject(layer: &Layer, tolerance: u8, (w, h): (usize, usize)) -> Option<Selection> {
    let colour = |i: usize| {
        let (x, y) = ((i % w) as i32 - layer.x, (i / w) as i32 - layer.y);
        if x < 0 || y < 0 || x as u32 >= layer.width || y as u32 >= layer.height { [0; 4] } else { layer.get_pixel(x as u32, y as u32) }
    };
    let edge: Vec<usize> = (0..w * h).filter(|i| i % w == 0 || i % w == w - 1 || i / w == 0 || i / w == h - 1).collect();
    let mut sum = [0u64; 4];
    for &i in &edge {
        for (total, v) in sum.iter_mut().zip(colour(i)) {
            *total += u64::from(v);
        }
    }
    let mean = sum.map(|v| (v / edge.len().max(1) as u64) as u8);
    let mut mask = vec![255u8; w * h];
    let mut todo = edge;
    while let Some(i) = todo.pop() {
        if mask[i] == 0 || colour(i).iter().zip(mean).any(|(a, b)| a.abs_diff(b) > tolerance) {
            continue;
        }
        mask[i] = 0;
        let (x, y) = (i % w, i / w);
        todo.extend([(x > 0).then(|| i - 1), (x + 1 < w).then(|| i + 1), (y > 0).then(|| i - w), (y + 1 < h).then(|| i + w)].into_iter().flatten());
    }
    from_mask(&mask, w, h).filter(|s| s.mask.as_ref().is_some_and(|m| m.len() < w * h || m.contains(&0)))
}

/// Grows from the pixels within `radius` of the points to all joined pixels
/// whose color is within `tolerance` of one found under them.
pub fn quick(layer: &Layer, points: &[(f32, f32)], radius: f32, tolerance: u8, (w, h): (usize, usize)) -> Option<Selection> {
    let colour = |i: usize| {
        let (x, y) = ((i % w) as i32 - layer.x, (i / w) as i32 - layer.y);
        if x < 0 || y < 0 || x as u32 >= layer.width || y as u32 >= layer.height { [0; 4] } else { layer.get_pixel(x as u32, y as u32) }
    };
    let r = radius.max(0.5);
    let mut todo = Vec::new();
    for &(px, py) in points {
        for y in (py - r).max(0.0) as usize..((py + r).ceil().max(0.0) as usize).min(h) {
            for x in (px - r).max(0.0) as usize..((px + r).ceil().max(0.0) as usize).min(w) {
                if (x as f32 + 0.5 - px).hypot(y as f32 + 0.5 - py) <= r {
                    todo.push(y * w + x);
                }
            }
        }
    }
    let mut seeds: Vec<[u8; 4]> = Vec::new();
    let near = |a: [u8; 4], b: [u8; 4]| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= tolerance);
    for &i in &todo {
        let c = colour(i);
        if !seeds.iter().any(|&s| near(s, c)) {
            seeds.push(c);
        }
    }
    let mut mask = vec![0; w * h];
    while let Some(i) = todo.pop() {
        if mask[i] != 0 || !seeds.iter().any(|&s| near(s, colour(i))) {
            continue;
        }
        mask[i] = 255;
        let (x, y) = (i % w, i / w);
        todo.extend([(x > 0).then(|| i - 1), (x + 1 < w).then(|| i + 1), (y > 0).then(|| i - w), (y + 1 < h).then(|| i + w)].into_iter().flatten());
    }
    from_mask(&mask, w, h)
}

/// A quick selection with its jagged outline smoothed and slightly softened.
pub fn enhance_edge(s: Selection, (w, h): (usize, usize)) -> Option<Selection> {
    let by = crate::refine::Refine { smooth: 3, feather: 1, ..Default::default() };
    from_mask(&crate::refine::refine(to_mask(Some(&s), w, h), w, h, by), w, h)
}

/// The whole picture as one layer, for tools that sample all layers.
pub fn flat(layers: &[Layer], w: u32, h: u32) -> Layer {
    let mut flat = Layer::new_transparent(String::new(), String::new(), w, h);
    flat.pixels = crate::canvas::composite_layers(w, h, layers);
    flat
}

/// `subject` looked for inside the box only; `x1` and `y1` are outside it.
pub fn object(layer: &Layer, [x0, y0, x1, y1]: [i32; 4], tolerance: u8, (w, h): (usize, usize)) -> Option<Selection> {
    let (x0, y0) = (x0.max(0), y0.max(0));
    let (x1, y1) = (x1.min(w as i32), y1.min(h as i32));
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let mut part = layer.clone();
    // The box becomes the whole canvas for the search.
    (part.x, part.y) = (layer.x - x0, layer.y - y0);
    let mut found = subject(&part, tolerance, ((x1 - x0) as usize, (y1 - y0) as usize))?;
    (found.x0, found.x1, found.y0, found.y1) = (found.x0 + x0, found.x1 + x0, found.y0 + y0, found.y1 + y0);
    Some(found)
}

/// The border of a masked selection as horizontal and vertical segments in canvas pixels.
pub fn border(s: &Selection) -> Vec<[(i32, i32); 2]> {
    let mut out = Vec::new();
    // Rows between pixels, then columns between pixels; neighboring edges are merged.
    for y in s.y0..=s.y1 {
        let mut start = None;
        for x in s.x0..=s.x1 {
            let edge = x < s.x1 && (inside(s, x, y - 1) != inside(s, x, y));
            match (edge, start) {
                (true, None) => start = Some(x),
                (false, Some(from)) => {
                    out.push([(from, y), (x, y)]);
                    start = None;
                }
                _ => {}
            }
        }
    }
    for x in s.x0..=s.x1 {
        let mut start = None;
        for y in s.y0..=s.y1 {
            let edge = y < s.y1 && (inside(s, x - 1, y) != inside(s, x, y));
            match (edge, start) {
                (true, None) => start = Some(y),
                (false, Some(from)) => {
                    out.push([(x, from), (x, y)]);
                    start = None;
                }
                _ => {}
            }
        }
    }
    out
}

/// Coverage test that ignores inversion, which the caller outlines with the canvas edge.
fn inside(s: &Selection, x: i32, y: i32) -> bool {
    s.contains(x, y) != s.inverted
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: (usize, usize) = (10, 10);

    fn boxed(x0: i32, y0: i32, x1: i32, y1: i32) -> Selection {
        Selection::shape(x0, y0, x1, y1, false)
    }

    fn count(s: &Option<Selection>) -> usize {
        to_mask(s.as_ref(), 10, 10).iter().filter(|v| **v >= 128).count()
    }

    #[test]
    fn combining_two_boxes_counts_the_right_pixels() {
        let (a, b) = (boxed(0, 0, 4, 4), boxed(2, 2, 6, 6));
        let run = |how| count(&combine(Some(&a), Some(b.clone()), how, SIZE));
        assert_eq!(run(Combine::Add), 28);
        assert_eq!(run(Combine::Subtract), 12);
        assert_eq!(run(Combine::Intersect), 4);
        assert_eq!(run(Combine::New), 16);
        assert!(combine(Some(&a), Some(a.clone()), Combine::Subtract, SIZE).is_none());
        assert!(combine(None, Some(a.clone()), Combine::Subtract, SIZE).is_none());
    }

    #[test]
    fn polygon_wand_and_feather() {
        assert_eq!(count(&polygon(&[(1.0, 1.0), (5.0, 1.0), (5.0, 4.0), (1.0, 4.0)], SIZE)), 12);
        assert!(polygon(&[(1.0, 1.0), (5.0, 1.0)], SIZE).is_none());
        let mut layer = Layer::new_filled("l".into(), "l".into(), 10, 10, [255; 4]);
        for y in 0..10 {
            layer.set_pixel(5, y, [0, 0, 0, 255]);
        }
        assert_eq!(count(&wand(&layer, (0, 0), 10, SIZE)), 50);
        assert!(wand(&layer, (10, 0), 10, SIZE).is_none());
        let soft = feather(boxed(3, 3, 7, 7), 2, SIZE).unwrap();
        assert!((1..255).contains(&soft.coverage(2, 4)));
        assert_eq!(feather(boxed(3, 3, 7, 7), 0, SIZE), Some(boxed(3, 3, 7, 7)));
    }
}
