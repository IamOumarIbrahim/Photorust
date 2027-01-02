//! Select > Select and Mask and Color Range: reshaping and making coverage masks.
use image::{imageops, GrayImage};

use crate::engine::RustEngine;
use crate::error::{PhotoRustError, Result};
use crate::mask::Mask;

#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Refine {
    /// Rounds corners and removes jagged bits, 0 to 100 pixels.
    pub smooth: u32,
    /// Softens the edge, 0 to 250 pixels.
    pub feather: u32,
    /// Sharpens a soft edge, 0 to 100 percent.
    pub contrast: u32,
    /// Grows (positive) or shrinks the area, -50 to 50 pixels.
    pub shift: i32,
}

impl Refine {
    pub fn is_valid(&self) -> bool {
        self.smooth <= 100 && self.feather <= 250 && self.contrast <= 100 && (-50..=50).contains(&self.shift)
    }
}

fn blur(mask: Vec<u8>, w: usize, h: usize, radius: u32) -> Vec<u8> {
    match GrayImage::from_raw(w as u32, h as u32, mask.clone()) {
        Some(picture) if radius > 0 => imageops::blur(&picture, radius as f32 / 2.0).into_raw(),
        _ => mask,
    }
}

/// Each value becomes the highest (or lowest) within `n` pixels along x, then y.
fn spread(mut mask: Vec<u8>, w: usize, h: usize, n: usize, grow: bool) -> Vec<u8> {
    let pick = |a: u8, b: u8| if grow { a.max(b) } else { a.min(b) };
    for (lines, length, step, next) in [(h, w, 1, w), (w, h, w, 1)] {
        let from = mask.clone();
        for line in 0..lines {
            for i in 0..length {
                let near = i.saturating_sub(n)..=(i + n).min(length - 1);
                let start = from[line * next + i * step];
                mask[line * next + i * step] = near.map(|j| from[line * next + j * step]).fold(start, pick);
            }
        }
    }
    mask
}

/// Smooth, then feather, then contrast, then shift the edge.
pub fn refine(mut mask: Vec<u8>, w: usize, h: usize, by: Refine) -> Vec<u8> {
    if by.smooth > 0 {
        mask = blur(mask, w, h, by.smooth);
        mask.iter_mut().for_each(|v| *v = if *v >= 128 { 255 } else { 0 });
    }
    mask = blur(mask, w, h, by.feather);
    if by.contrast >= 100 {
        mask.iter_mut().for_each(|v| *v = if *v >= 128 { 255 } else { 0 });
    } else if by.contrast > 0 {
        let k = 100.0 / (100 - by.contrast) as f32;
        mask.iter_mut().for_each(|v| *v = ((f32::from(*v) - 127.5) * k + 127.5).round().clamp(0.0, 255.0) as u8);
    }
    if by.shift != 0 {
        mask = spread(mask, w, h, by.shift.unsigned_abs() as usize, by.shift > 0);
    }
    mask
}

/// How close each RGBA pixel is to `color`: full on a match, none past `fuzziness`.
pub fn color_range(pixels: &[u8], color: [u8; 3], fuzziness: u32) -> Vec<u8> {
    let reach = (fuzziness + 1) as f32;
    pixels
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| {
            let far = (0..3).map(|c| p[c].abs_diff(color[c])).max().unwrap_or(0);
            ((1.0 - f32::from(far) / reach).max(0.0) * f32::from(p[3])).round() as u8
        })
        .collect()
}

impl RustEngine {
    /// What Select and Mask works on: the selection, or else the layer's mask.
    pub fn refine_source(&self) -> Result<Vec<u8>> {
        let a = self.active.as_ref().ok_or(PhotoRustError::NoActiveProject)?;
        let (w, h) = (a.meta.width as usize, a.meta.height as usize);
        let at = |i: usize| ((i % w) as i32, (i / w) as i32);
        if let Some(s) = &a.selection {
            Ok((0..w * h).map(|i| s.coverage(at(i).0, at(i).1)).collect())
        } else if let Some(m) = a.current_layer().and_then(|l| l.mask.as_ref()) {
            Ok((0..w * h).map(|i| m.coverage(at(i).0, at(i).1)).collect())
        } else {
            Err(PhotoRustError::NoSelection)
        }
    }

    pub(crate) fn select_and_mask_now(&mut self, by: Refine, to_mask: bool) -> Result<()> {
        let source = self.refine_source()?;
        let a = self.active.as_ref().ok_or(PhotoRustError::NoActiveProject)?;
        let (w, h) = (a.meta.width as usize, a.meta.height as usize);
        self.use_coverage(refine(source, w, h, by), to_mask)
    }

    pub(crate) fn select_color_range_now(&mut self, color: [u8; 3], fuzziness: u32, to_mask: bool) -> Result<()> {
        let a = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        // Of the layer itself, so that an existing mask does not hide what is picked.
        let mut layer = a.current_layer().ok_or(PhotoRustError::NoActiveProject)?.clone();
        layer.mask = None;
        let seen = crate::canvas::composite_layers(a.meta.width, a.meta.height, std::slice::from_ref(&layer));
        self.use_coverage(color_range(&seen, color, fuzziness), to_mask)
    }

    /// Makes `coverage`, one value per canvas pixel, the selection or the layer's mask.
    fn use_coverage(&mut self, coverage: Vec<u8>, to_mask: bool) -> Result<()> {
        let a = self.active.as_ref().ok_or(PhotoRustError::NoActiveProject)?;
        let (w, h) = (a.meta.width, a.meta.height);
        let selection = crate::selection::from_mask(&coverage, w as usize, h as usize).ok_or(PhotoRustError::NoSelection)?;
        if !to_mask {
            if let Some(a) = self.active.as_mut() {
                a.selection = Some(selection);
            }
            return Ok(());
        }
        self.push_undo_snapshot("Layer Mask");
        let a = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        a.selection = None;
        let layer = a.current_layer_mut().ok_or(PhotoRustError::NoActiveProject)?;
        let mut mask = Mask::filled(w, h, 0);
        mask.set_data(coverage);
        // A masked layer is no longer a Background.
        (layer.background, layer.locked) = (false, layer.locked && !layer.background);
        layer.mask = Some(Box::new(mask));
        a.mark_dirty();
        Ok(())
    }
}
