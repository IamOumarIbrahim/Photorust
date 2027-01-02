//! Photoshop's Select > Modify, Grow and Similar, Edit > Stroke, and the canvas
//! commands that work out their own size: Crop, Trim and Reveal All.
use serde::Deserialize;

use crate::canvas::{MAX_CANVAS_DIM, Selection};
use crate::engine::RustEngine;
use crate::error::{PhotoRustError, Result};
use crate::selection::{feather, from_mask};

pub const MAX_MODIFY: u32 = 100;
/// Grow and Similar treat colors this close to a selected one as alike.
const TOLERANCE: u8 = 32;

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Modify {
    Expand,
    Contract,
    Border,
    Smooth,
    Feather,
}

impl Modify {
    pub const ALL: [(Modify, &'static str); 5] =
        [(Modify::Border, "Border"), (Modify::Smooth, "Smooth"), (Modify::Expand, "Expand"), (Modify::Contract, "Contract"), (Modify::Feather, "Feather")];
}

/// Squared distance along a line to the nearest zero of `f`, by lower envelope.
fn transform(f: &[f32]) -> Vec<f32> {
    let n = f.len();
    let (mut at, mut from, mut k) = (vec![0usize; n], vec![f32::NEG_INFINITY; n + 1], 0);
    for q in 1..n {
        loop {
            let p = at[k];
            let s = ((f[q] + (q * q) as f32) - (f[p] + (p * p) as f32)) / (2.0 * (q as f32 - p as f32));
            if s > from[k] {
                k += 1;
                (at[k], from[k]) = (q, s);
                break;
            }
            if k == 0 {
                at[0] = q;
                break;
            }
            k -= 1;
        }
    }
    let mut j = 0;
    (0..n)
        .map(|q| {
            while j < k && from[j + 1] < q as f32 {
                j += 1;
            }
            let d = q as f32 - at[j] as f32;
            d * d + f[at[j]]
        })
        .collect()
}

/// Squared distance of every pixel to the nearest pixel where `target` holds.
fn distances(mask: &[bool], w: usize, h: usize, target: bool) -> Vec<f32> {
    // Large but finite, so the envelope arithmetic stays defined.
    const FAR: f32 = 1e12;
    let mut d: Vec<f32> = mask.iter().map(|&v| if v == target { 0.0 } else { FAR }).collect();
    for x in 0..w {
        let column: Vec<f32> = (0..h).map(|y| d[y * w + x]).collect();
        for (y, v) in transform(&column).into_iter().enumerate() {
            d[y * w + x] = v;
        }
    }
    for row in d.chunks_mut(w) {
        let done = transform(row);
        row.copy_from_slice(&done);
    }
    d
}

/// Each pixel becomes what most of the square of `radius` around it is.
fn majority(mask: &[bool], w: usize, h: usize, radius: usize) -> Vec<bool> {
    let mut sum = vec![0u32; (w + 1) * (h + 1)];
    for y in 0..h {
        for x in 0..w {
            sum[(y + 1) * (w + 1) + x + 1] = u32::from(mask[y * w + x]) + sum[y * (w + 1) + x + 1] + sum[(y + 1) * (w + 1) + x] - sum[y * (w + 1) + x];
        }
    }
    (0..w * h)
        .map(|i| {
            let (x, y) = (i % w, i / w);
            let (x0, y0) = (x.saturating_sub(radius), y.saturating_sub(radius));
            let (x1, y1) = ((x + radius + 1).min(w), (y + radius + 1).min(h));
            let on = sum[y1 * (w + 1) + x1] + sum[y0 * (w + 1) + x0] - sum[y0 * (w + 1) + x1] - sum[y1 * (w + 1) + x0];
            on as usize * 2 > (x1 - x0) * (y1 - y0)
        })
        .collect()
}

fn reshape(mask: &[bool], w: usize, h: usize, how: Modify, by: u32) -> Vec<bool> {
    let grown = |by: f32| -> Vec<bool> {
        // Rounded corners, and never more than `by` straight out from an edge.
        distances(mask, w, h, true).iter().map(|&d| d <= by * (by + 1.0)).collect()
    };
    let shrunk = |by: f32| -> Vec<bool> { distances(mask, w, h, false).iter().map(|&d| d > by * by).collect() };
    match how {
        Modify::Expand => grown(by as f32),
        Modify::Contract => shrunk(by as f32),
        Modify::Border => {
            let half = by as f32 / 2.0;
            grown(half).into_iter().zip(shrunk(half)).map(|(a, b)| a && !b).collect()
        }
        _ => majority(mask, w, h, by as usize),
    }
}

/// A Content-Aware Fill taken out of the engine.
pub struct FillJob {
    document: String,
    layer: crate::canvas::Layer,
    before: Vec<u8>,
    hole: Vec<bool>,
}

impl FillJob {
    pub fn run(&mut self) -> Result<()> {
        if crate::content_fill::fill(&mut self.layer, &self.hole) { Ok(()) } else { Err(PhotoRustError::NothingToFill) }
    }
}

impl RustEngine {
    fn canvas(&self) -> Result<(usize, usize)> {
        let meta = self.check_project().ok_or(PhotoRustError::NoActiveProject)?;
        Ok((meta.width as usize, meta.height as usize))
    }

    fn selected(&self) -> Result<(Selection, Vec<u8>)> {
        let (w, h) = self.canvas()?;
        let selection = self.active.as_ref().and_then(|a| a.selection.clone()).ok_or(PhotoRustError::NoSelection)?;
        let mask = (0..w * h).map(|i| selection.coverage((i % w) as i32, (i / w) as i32)).collect();
        Ok((selection, mask))
    }

    fn set_mask(&mut self, selection: Option<Selection>) {
        if let Some(active) = self.active.as_mut() {
            active.selection = selection;
        }
    }

    pub fn modify_selection(&mut self, how: Modify, by: u32) -> Result<()> {
        if !(1..=MAX_MODIFY).contains(&by) {
            return Err(PhotoRustError::BadAmount(MAX_MODIFY));
        }
        let (w, h) = self.canvas()?;
        let (selection, mask) = self.selected()?;
        let result = if how == Modify::Feather {
            feather(selection, by, (w, h))
        } else {
            let hard: Vec<bool> = mask.iter().map(|&v| v >= 128).collect();
            let out: Vec<u8> = reshape(&hard, w, h, how, by).into_iter().map(|v| if v { 255 } else { 0 }).collect();
            from_mask(&out, w, h)
        };
        self.set_mask(result);
        Ok(())
    }

    /// Adds alike colors of the active layer: touching ones, or with `similar`
    /// those anywhere.
    pub fn grow_selection(&mut self, similar: bool) -> Result<()> {
        let (w, h) = self.canvas()?;
        let (_, mut mask) = self.selected()?;
        let layer = self.active.as_ref().and_then(|a| a.current_layer()).ok_or(PhotoRustError::NoActiveProject)?;
        let color = |i: usize| {
            let (x, y) = ((i % w) as i32 - layer.x, (i / w) as i32 - layer.y);
            if x < 0 || y < 0 || x as u32 >= layer.width || y as u32 >= layer.height { [0; 4] } else { layer.get_pixel(x as u32, y as u32) }
        };
        let (mut low, mut high) = ([255u8; 4], [0u8; 4]);
        for i in (0..w * h).filter(|&i| mask[i] >= 128) {
            for (c, v) in color(i).into_iter().enumerate() {
                (low[c], high[c]) = (low[c].min(v), high[c].max(v));
            }
        }
        let alike = |i: usize| color(i).iter().enumerate().all(|(c, &v)| v >= low[c].saturating_sub(TOLERANCE) && v <= high[c].saturating_add(TOLERANCE));
        if similar {
            for (i, m) in mask.iter_mut().enumerate() {
                if alike(i) {
                    *m = 255;
                }
            }
        } else {
            let mut todo: Vec<usize> = (0..w * h).filter(|&i| mask[i] >= 128).collect();
            while let Some(i) = todo.pop() {
                let (x, y) = (i % w, i / w);
                for n in [(x > 0).then(|| i - 1), (x + 1 < w).then(|| i + 1), (y > 0).then(|| i - w), (y + 1 < h).then(|| i + w)].into_iter().flatten() {
                    if mask[n] < 128 && alike(n) {
                        mask[n] = 255;
                        todo.push(n);
                    }
                }
            }
        }
        self.set_mask(from_mask(&mask, w, h));
        Ok(())
    }

    pub fn reselect(&mut self) -> Result<()> {
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        if active.selection.is_none() {
            active.selection = Some(active.deselected.clone().ok_or(PhotoRustError::NoSelection)?);
        }
        Ok(())
    }

    /// Paints a band of `width` pixels along the selection's edge, on the active layer.
    pub fn stroke_selection(&mut self, width: u32, color: [u8; 3]) -> Result<()> {
        let (before, _) = self.selected()?;
        self.modify_selection(Modify::Border, width)?;
        let [r, g, b] = color;
        let done = self.fill_with([r, g, b], 1.0, crate::style::BlendMode::Normal, false);
        self.set_mask(Some(before));
        done
    }

    /// Rebuilds what is selected on the active layer from the rest of it.
    pub fn content_aware_fill(&mut self) -> Result<()> {
        let mut job = self.prepare_fill()?;
        job.run()?;
        self.apply_fill(job)
    }

    /// Copies what a fill needs, so that it can run away from the engine.
    pub fn prepare_fill(&mut self) -> Result<FillJob> {
        let (w, h) = self.canvas()?;
        let (_, mask) = self.selected()?;
        let active = self.active.as_ref().ok_or(PhotoRustError::NoActiveProject)?;
        let layer = active.current_layer().ok_or(PhotoRustError::NoActiveProject)?.clone();
        if layer.locked && !layer.background || layer.text.is_some() {
            return Err(PhotoRustError::NothingToFill);
        }
        let hole: Vec<bool> = (0..layer.width as usize * layer.height as usize)
            .map(|i| {
                let (x, y) = (layer.x + (i % layer.width as usize) as i32, layer.y + (i / layer.width as usize) as i32);
                x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h && mask[y as usize * w + x as usize] >= 128
            })
            .collect();
        Ok(FillJob { document: active.meta.id.clone(), before: layer.pixels.clone(), layer, hole })
    }

    /// Puts a finished fill back, unless the layer changed while it ran.
    pub fn apply_fill(&mut self, job: FillJob) -> Result<()> {
        let unchanged = self.active.as_ref().is_some_and(|a| {
            a.meta.id == job.document && a.layers.iter().any(|l| l.id == job.layer.id && l.pixels == job.before)
        });
        if !unchanged {
            return Err(PhotoRustError::FillOutdated);
        }
        self.push_undo_snapshot("Content-Aware Fill");
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        if let Some(target) = active.layers.iter_mut().find(|l| l.id == job.layer.id) {
            target.pixels = job.layer.pixels;
            active.mark_dirty();
        }
        Ok(())
    }

    /// Select > Transform Selection: the selection's box mapped onto the corners.
    /// The pixels stay as they are.
    pub fn transform_selection(&mut self, quad: &crate::distort::Quad) -> Result<()> {
        if !crate::distort::usable(quad) {
            return Err(PhotoRustError::Io(std::io::Error::other("The corners must go clockwise from the top left without crossing")));
        }
        let (w, h) = self.canvas()?;
        let (_, mask) = self.selected()?;
        let bounds = from_mask(&mask, w, h).ok_or(PhotoRustError::NoSelection)?;
        let mut source = crate::canvas::Layer::new_transparent("mask".into(), "mask".into(), w as u32, h as u32);
        for (p, v) in source.pixels.chunks_exact_mut(4).zip(&mask) {
            p.copy_from_slice(&[0, 0, 0, *v]);
        }
        let mut out = source.clone();
        let from = (bounds.x0 as f32, bounds.y0 as f32, bounds.x1 as f32, bounds.y1 as f32);
        crate::distort::distort(&mut out, &source, from, quad, w as u32, h as u32);
        let moved: Vec<u8> = (0..w * h)
            .map(|i| {
                let (x, y) = ((i % w) as i32 - out.x, (i / w) as i32 - out.y);
                if x < 0 || y < 0 || x >= out.width as i32 || y >= out.height as i32 { 0 } else { out.get_pixel(x as u32, y as u32)[3] }
            })
            .collect();
        let next = from_mask(&moved, w, h).ok_or(PhotoRustError::NoSelection)?;
        self.set_mask(Some(next));
        Ok(())
    }

    /// The box around the selection, if there is one.
    pub fn selection_bounds(&self) -> Option<(f32, f32, f32, f32)> {
        let (w, h) = self.canvas().ok()?;
        let (_, mask) = self.selected().ok()?;
        from_mask(&mask, w, h).map(|b| (b.x0 as f32, b.y0 as f32, b.x1 as f32, b.y1 as f32))
    }

    /// Redoes the last undone step, or else undoes the last one (Ctrl+Alt+Z).
    pub fn toggle_last_state(&mut self) -> bool {
        self.redo() || self.undo()
    }

    /// Image > Duplicate: the active document again, as a new unsaved one.
    pub fn duplicate_document(&mut self) -> Result<()> {
        self.commit_live_preview();
        let source = self.active.as_ref().ok_or(PhotoRustError::NoActiveProject)?;
        let (meta, layers, channels, guides) = (source.meta.clone(), source.layers.clone(), source.channels.clone(), source.guides.clone());
        let counter_source = source.clone();
        self.run_project(crate::canvas::CanvasSpec { name: format!("{} copy", meta.name), width: meta.width, height: meta.height, background: meta.background })?;
        let copy = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        copy.take_content(&counter_source);
        copy.meta.resolution = meta.resolution;
        (copy.layers, copy.channels, copy.guides) = (layers, channels, guides);
        copy.mark_dirty();
        Ok(())
    }

    pub fn last_filter_again(&mut self) -> Result<()> {
        let filter = self.last_filter.ok_or(PhotoRustError::NoLastFilter)?;
        self.apply_filter(filter)
    }

    pub fn crop_to_selection(&mut self) -> Result<()> {
        let (w, h) = self.canvas()?;
        let (_, mask) = self.selected()?;
        let bounds = from_mask(&mask, w, h).ok_or(PhotoRustError::NoSelection)?;
        self.crop_now(bounds.x0, bounds.y0, bounds.x1, bounds.y1)
    }

    /// Cuts away the transparent border or, on an opaque picture, the border in
    /// the top left pixel's color.
    pub fn trim(&mut self) -> Result<()> {
        let (w, h) = self.canvas()?;
        let picture = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?.composite();
        let see_through = picture.chunks_exact(4).any(|p| p[3] == 0);
        let corner = picture[..4].to_vec();
        let kept: Vec<u8> = picture.chunks_exact(4).map(|p| if if see_through { p[3] > 0 } else { p != corner.as_slice() } { 255 } else { 0 }).collect();
        match from_mask(&kept, w, h) {
            Some(b) => self.crop_now(b.x0, b.y0, b.x1, b.y1),
            None => Ok(()),
        }
    }

    /// Grows the canvas until nothing on any layer is hidden outside it.
    pub fn reveal_all(&mut self) -> Result<()> {
        let (w, h) = self.canvas()?;
        let active = self.active.as_ref().ok_or(PhotoRustError::NoActiveProject)?;
        let (mut x0, mut y0, mut x1, mut y1) = (0, 0, w as i32, h as i32);
        // A Background layer cannot reach past the canvas, so it hides nothing.
        for layer in active.layers.iter().filter(|l| !l.background && l.pixels.chunks_exact(4).any(|p| p[3] > 0)) {
            let (a, b, c, d) = layer.content_bounds();
            (x0, y0, x1, y1) = (x0.min(a as i32), y0.min(b as i32), x1.max(c as i32), y1.max(d as i32));
        }
        let (width, height) = ((x1 - x0) as u32, (y1 - y0) as u32);
        if width > MAX_CANVAS_DIM || height > MAX_CANVAS_DIM {
            return Err(PhotoRustError::InvalidCanvasSize { width, height });
        }
        if (width as usize, height as usize) == (w, h) {
            return Ok(());
        }
        self.push_undo_snapshot("Reveal All");
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        (active.meta.width, active.meta.height) = (width, height);
        for layer in active.layers.iter_mut().chain(&mut active.channels) {
            layer.shift(-x0, -y0);
            let fill = if layer.background { [255; 4] } else { [0; 4] };
            layer.cover(width, height, fill);
        }
        active.move_guides(|vertical, p| p - if vertical { x0 } else { y0 });
        active.selection = None;
        active.mark_dirty();
        Ok(())
    }
}
