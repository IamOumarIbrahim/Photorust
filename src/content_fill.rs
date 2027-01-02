//! Content-Aware Fill: rebuilds the selection from patches found elsewhere in
//! the layer. No model and no network.
use crate::canvas::Layer;

const PATCH: i32 = 3;
/// Random places tried per pixel, at ever smaller distances around the best.
const TRIES: u32 = 24;

struct Dice(u32);

impl Dice {
    /// A number in `-reach..=reach` (xorshift, so a fill is repeatable).
    fn within(&mut self, reach: i32) -> i32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 % (2 * reach as u32 + 1)) as i32 - reach
    }
}

/// Fills the pixels marked in `hole`, from the rim inwards. Each takes the center
/// of the best matching patch, starting from where its filled neighbors copied.
/// Returns false when there is nothing outside the hole to copy.
pub fn fill(layer: &mut Layer, hole: &[bool]) -> bool {
    let (w, h) = (layer.width as i32, layer.height as i32);
    if hole.len() != (w * h) as usize {
        return false;
    }
    let index = |x: i32, y: i32| (y * w + x) as usize;
    let inside = |x: i32, y: i32| x >= 0 && y >= 0 && x < w && y < h;
    let sources: Vec<(i32, i32)> =
        (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).filter(|&(x, y)| !hole[index(x, y)] && layer.pixels[index(x, y) * 4 + 3] > 0).collect();
    if sources.is_empty() {
        return false;
    }
    let usable = |x: i32, y: i32, pixels: &[u8]| inside(x, y) && !hole[index(x, y)] && pixels[index(x, y) * 4 + 3] > 0;
    let mut unknown = hole.to_vec();
    let mut from: Vec<Option<(i32, i32)>> = vec![None; hole.len()];
    let mut dice = Dice(0x9E37_79B9);
    let around = [(1, 0), (-1, 0), (0, 1), (0, -1)];
    let mut rim: Vec<(i32, i32)> = (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .filter(|&(x, y)| unknown[index(x, y)] && around.iter().any(|&(dx, dy)| inside(x + dx, y + dy) && !unknown[index(x + dx, y + dy)]))
        .collect();
    let mut queued = vec![false; hole.len()];
    rim.iter().for_each(|&(x, y)| queued[index(x, y)] = true);
    let mut next = Vec::new();
    while !rim.is_empty() {
        for &(x, y) in &rim {
            let score = |cx: i32, cy: i32, limit: u64, pixels: &[u8], unknown: &[bool]| {
                let (mut sum, mut count) = (0u64, 0u64);
                for dy in -PATCH..=PATCH {
                    for dx in -PATCH..=PATCH {
                        let (tx, ty) = (x + dx, y + dy);
                        if !inside(tx, ty) || unknown[index(tx, ty)] {
                            continue;
                        }
                        count += 1;
                        // A patch that hangs off the picture or into the hole counts as unlike.
                        if !usable(cx + dx, cy + dy, pixels) {
                            sum += 4 * 128 * 128;
                            continue;
                        }
                        let (a, b) = (index(tx, ty) * 4, index(cx + dx, cy + dy) * 4);
                        sum += (0..4).map(|c| u64::from(pixels[a + c].abs_diff(pixels[b + c])).pow(2)).sum::<u64>();
                    }
                }
                (sum * 64).checked_div(count).map_or(limit, |s| s.min(limit))
            };
            let mut best = (u64::MAX, sources[0]);
            let consider = |cx: i32, cy: i32, best: &mut (u64, (i32, i32))| {
                if usable(cx, cy, &layer.pixels) {
                    let s = score(cx, cy, u64::MAX, &layer.pixels, &unknown);
                    if s < best.0 {
                        *best = (s, (cx, cy));
                    }
                }
            };
            // Neighbors' sources, shifted to this pixel, keep lines and textures going.
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (-1, -1), (1, -1), (-1, 1)] {
                if inside(x + dx, y + dy)
                    && let Some((sx, sy)) = from[index(x + dx, y + dy)]
                {
                    consider(sx - dx, sy - dy, &mut best);
                }
            }
            for _ in 0..TRIES {
                let (sx, sy) = sources[(dice.within(i32::MAX / 4).unsigned_abs() as usize) % sources.len()];
                consider(sx, sy, &mut best);
            }
            // Straight out of the hole in each direction, the nearest pixels often fit.
            for (dx, dy) in around {
                let (mut cx, mut cy) = (x, y);
                while inside(cx, cy) && hole[index(cx, cy)] {
                    (cx, cy) = (cx + dx, cy + dy);
                }
                for step in [PATCH + 1, 2 * PATCH + 2, 4 * PATCH + 4] {
                    consider(cx + dx * step, cy + dy * step, &mut best);
                }
            }
            let mut reach = w.max(h);
            while reach >= 1 {
                for _ in 0..3 {
                    let (bx, by) = best.1;
                    consider(bx + dice.within(reach), by + dice.within(reach), &mut best);
                }
                reach /= 2;
            }
            let (sx, sy) = best.1;
            let value = layer.get_pixel(sx as u32, sy as u32);
            layer.set_pixel(x as u32, y as u32, value);
            from[index(x, y)] = Some((sx, sy));
            unknown[index(x, y)] = false;
            for (dx, dy) in around {
                let (nx, ny) = (x + dx, y + dy);
                if inside(nx, ny) && unknown[index(nx, ny)] && !queued[index(nx, ny)] {
                    queued[index(nx, ny)] = true;
                    next.push((nx, ny));
                }
            }
        }
        std::mem::swap(&mut rim, &mut next);
        next.clear();
    }
    true
}
