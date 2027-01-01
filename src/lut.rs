//! Color Lookup: a 3D table from a .cube file, applied to the active layer.
use std::path::Path;

use crate::engine::RustEngine;
use crate::error::{PhotoRustError, Result};

pub struct Lut {
    size: usize,
    /// Output colors from 0 to 1; red changes fastest.
    table: Vec<[f32; 3]>,
}

impl Lut {
    pub fn parse(text: &str) -> std::result::Result<Self, String> {
        let (mut size, mut table) = (0, Vec::new());
        for line in text.lines().map(str::trim) {
            if let Some(n) = line.strip_prefix("LUT_3D_SIZE") {
                size = n.trim().parse().map_err(|_| "Bad LUT_3D_SIZE")?;
            } else if line.starts_with(|c: char| c.is_ascii_digit() || c == '-' || c == '.') {
                let v: Vec<f32> = line.split_whitespace().filter_map(|v| v.parse().ok()).collect();
                let v: [f32; 3] = v.try_into().map_err(|_| "A table line needs three numbers")?;
                table.push(v);
            }
        }
        if !(2..=129).contains(&size) || table.len() != size * size * size {
            return Err("Not a complete 3D .cube table".to_string());
        }
        Ok(Self { size, table })
    }

    /// Blends the eight table entries around `rgb`.
    pub fn map(&self, rgb: [u8; 3]) -> [u8; 3] {
        let n = self.size - 1;
        let at = rgb.map(|v| f32::from(v) / 255.0 * n as f32);
        let low = at.map(|v| (v as usize).min(n - 1));
        let mut out = [0.0; 3];
        for corner in 0..8 {
            let mut weight = 1.0;
            let mut index = 0;
            for c in (0..3).rev() {
                let up = (corner >> c) & 1;
                let part = at[c] - low[c] as f32;
                weight *= if up == 1 { part } else { 1.0 - part };
                index = index * self.size + low[c] + up;
            }
            for (o, v) in out.iter_mut().zip(self.table[index]) {
                *o += v * weight;
            }
        }
        out.map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8)
    }
}

impl RustEngine {
    /// Changes the active layer's colors through the table in a .cube file.
    pub fn color_lookup(&mut self, path: &Path) -> Result<()> {
        let bad = |m: String| PhotoRustError::Io(std::io::Error::other(m));
        let lut = Lut::parse(&std::fs::read_to_string(path)?).map_err(bad)?;
        self.ensure_paintable()?;
        self.push_undo_snapshot("Color Lookup");
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        if let Some(layer) = active.current_layer_mut() {
            for p in layer.pixels.as_chunks_mut::<4>().0 {
                let [r, g, b] = lut.map([p[0], p[1], p[2]]);
                (p[0], p[1], p[2]) = (r, g, b);
            }
            active.clip_to_selection(None);
            active.mark_dirty();
        }
        Ok(())
    }
}
