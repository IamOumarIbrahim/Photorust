//! Edit > Define Pattern and pattern fill, and the automatic Black & White mix.
use crate::canvas::Layer;
use crate::engine::RustEngine;
use crate::error::{PhotoRustError, Result};
use crate::filters::Filter;

/// A tile of RGBA pixels.
pub struct Pattern {
    pub width: u32,
    pub height: u32,
    pixels: Vec<u8>,
}

impl Default for Pattern {
    /// A gray checkerboard, used until a pattern is defined.
    fn default() -> Self {
        let pixels = (0..256).flat_map(|i| if (i % 16 < 8) == (i / 16 < 8) { [200, 200, 200, 255] } else { [120, 120, 120, 255] }).collect();
        Self { width: 16, height: 16, pixels }
    }
}

/// Each Black & White slider set to the brightness of the picture's colors in that
/// family; a family that is not there keeps the usual value.
pub fn auto_black_white(layer: &Layer) -> [i16; 6] {
    let (mut sum, mut count) = ([0.0f64; 6], [0u32; 6]);
    for p in layer.pixels.as_chunks::<4>().0 {
        let [r, g, b] = [p[0], p[1], p[2]].map(f32::from);
        let (high, low) = (r.max(g).max(b), r.min(g).min(b));
        if p[3] == 0 || high - low <= 8.0 {
            continue;
        }
        let sixth = if high == r { (g - b) / (high - low) } else if high == g { 2.0 + (b - r) / (high - low) } else { 4.0 + (r - g) / (high - low) };
        let family = sixth.round().rem_euclid(6.0) as usize;
        sum[family] += f64::from(0.299 * r + 0.587 * g + 0.114 * b) / 255.0 * 100.0;
        count[family] += 1;
    }
    let mut mix = [40, 60, 40, 60, 20, 80];
    for i in 0..6 {
        if count[i] > 0 {
            mix[i] = (sum[i] / f64::from(count[i])).round() as i16;
        }
    }
    mix
}

impl RustEngine {
    /// Keeps the selected part of the active layer, or all of it, as the pattern.
    pub fn define_pattern(&mut self) -> Result<()> {
        let active = self.active.as_ref().ok_or(PhotoRustError::NoActiveProject)?;
        let layer = active.current_layer().ok_or(PhotoRustError::NoActiveProject)?;
        let (x0, y0, x1, y1) = match &active.selection {
            Some(s) => (s.x0, s.y0, s.x1, s.y1),
            None => (0, 0, active.meta.width as i32, active.meta.height as i32),
        };
        let (width, height) = ((x1 - x0).max(1) as u32, (y1 - y0).max(1) as u32);
        let mut pixels = Vec::with_capacity(width as usize * height as usize * 4);
        for y in y0..y0 + height as i32 {
            for x in x0..x0 + width as i32 {
                let (lx, ly) = (x - layer.x, y - layer.y);
                let inside = lx >= 0 && ly >= 0 && (lx as u32) < layer.width && (ly as u32) < layer.height;
                pixels.extend(if inside { layer.get_pixel(lx as u32, ly as u32) } else { [0; 4] });
            }
        }
        self.pattern = Pattern { width, height, pixels };
        Ok(())
    }

    /// Repeats the pattern over the active layer, from the canvas corner.
    pub(crate) fn fill_pattern_now(&mut self) -> Result<()> {
        self.ensure_paintable()?;
        self.push_undo_snapshot("Pattern Fill");
        let tile = &self.pattern;
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        if let Some(layer) = active.current_layer_mut() {
            for y in 0..layer.height {
                for x in 0..layer.width {
                    let tx = (x as i32 + layer.x).rem_euclid(tile.width as i32) as usize;
                    let ty = (y as i32 + layer.y).rem_euclid(tile.height as i32) as usize;
                    let i = (ty * tile.width as usize + tx) * 4;
                    let mut color = [0; 4];
                    color.copy_from_slice(&tile.pixels[i..i + 4]);
                    layer.set_pixel(x, y, color);
                }
            }
            active.clip_to_selection(None);
            active.mark_dirty();
        }
        Ok(())
    }

    /// Black & White with sliders chosen from the active layer's own colors.
    pub fn auto_black_and_white(&mut self) -> Result<()> {
        let layer = self.active.as_ref().and_then(|a| a.current_layer()).ok_or(PhotoRustError::NoActiveProject)?;
        let mix = auto_black_white(layer);
        self.apply_filter(Filter::BlackWhiteMix(mix))
    }
}
