use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

use crate::error::{PhotoRustError, Result};
use crate::style::{LayerStyle, composite_styled};

pub const MIN_CANVAS_DIM: u32 = 16;
pub const MAX_CANVAS_DIM: u32 = 8192;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolKind {
    Move,
    Brush,
    Eraser,
    Fill,
    Eyedropper,
    Rect,
    Ellipse,
    Hand,
    RotateView,
    Zoom,
    MarqueeRect,
    MarqueeEllipse,
    MarqueeRow,
    MarqueeColumn,
    Lasso,
    PolygonLasso,
    MagicWand,
    QuickSelect,
    PerspectiveCrop,
    Slice,
    ObjectSelect,
    CloneStamp,
    Healing,
    Remove,
    Type,
    Crop,
    Gradient,
    Dodge,
    Burn,
    Sponge,
    Blur,
    Sharpen,
    Smudge,
    Pen,
}

impl ToolKind {
    pub fn is_marquee(self) -> bool {
        use ToolKind::*;
        matches!(self, MarqueeRect | MarqueeEllipse | MarqueeRow | MarqueeColumn)
    }

    pub fn is_selector(self) -> bool {
        use ToolKind::*;
        self.is_marquee() || matches!(self, Lasso | PolygonLasso | MagicWand)
    }

    /// The tool's name without its shortcut, for History steps.
    pub fn history_name(self) -> &'static str {
        self.label().split(" (").next().unwrap_or_default()
    }

    pub fn label(self) -> &'static str {
        match self {
            ToolKind::Move => "Move (V)",
            ToolKind::Brush => "Brush (B)",
            ToolKind::Eraser => "Eraser (E)",
            ToolKind::Fill => "Fill (G)",
            ToolKind::Eyedropper => "Picker (I)",
            ToolKind::Rect => "Rect (U)",
            ToolKind::Ellipse => "Ellipse (U)",
            ToolKind::Hand => "Hand (H)",
            ToolKind::RotateView => "Rotate View (R)",
            ToolKind::Zoom => "Zoom (Z)",
            ToolKind::MarqueeRect => "Rectangular Marquee (M)",
            ToolKind::MarqueeEllipse => "Elliptical Marquee (M)",
            ToolKind::MarqueeRow => "Single Row Marquee",
            ToolKind::MarqueeColumn => "Single Column Marquee",
            ToolKind::Crop => "Crop (C)",
            ToolKind::Lasso => "Lasso (L)",
            ToolKind::PolygonLasso => "Polygonal Lasso",
            ToolKind::MagicWand => "Magic Wand (W)",
            ToolKind::QuickSelect => "Quick Selection",
            ToolKind::PerspectiveCrop => "Perspective Crop",
            ToolKind::Slice => "Slice",
            ToolKind::ObjectSelect => "Object Selection",
            ToolKind::CloneStamp => "Clone Stamp (S)",
            ToolKind::Healing => "Healing Brush (J)",
            ToolKind::Remove => "Remove (J)",
            ToolKind::Type => "Type (T)",
            ToolKind::Gradient => "Gradient (G)",
            ToolKind::Dodge => "Dodge (O)",
            ToolKind::Burn => "Burn (O)",
            ToolKind::Sponge => "Sponge (O)",
            ToolKind::Blur => "Blur",
            ToolKind::Sharpen => "Sharpen",
            ToolKind::Smudge => "Smudge",
            ToolKind::Pen => "Pen (P)",
        }
    }
}

/// The selected part of the canvas: a box or the ellipse inside it, possibly inverted.
/// `x1` and `y1` are exclusive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selection {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
    pub ellipse: bool,
    pub inverted: bool,
    /// Coverage of each pixel of the box, row by row, for shapes that a box or an
    /// ellipse cannot describe and for feathered edges.
    pub mask: Option<std::sync::Arc<Vec<u8>>>,
}

impl Selection {
    /// A plain box or ellipse.
    pub fn shape(x0: i32, y0: i32, x1: i32, y1: i32, ellipse: bool) -> Self {
        Self { x0, y0, x1, y1, ellipse, inverted: false, mask: None }
    }

    /// How much of the canvas pixel is selected, from 0 to 255.
    pub fn coverage(&self, x: i32, y: i32) -> u8 {
        let mut inside = x >= self.x0 && x < self.x1 && y >= self.y0 && y < self.y1;
        let mut value = 0;
        if let (true, Some(mask)) = (inside, &self.mask) {
            value = mask[((y - self.y0) * (self.x1 - self.x0) + x - self.x0) as usize];
        } else {
            if inside && self.ellipse {
                let (rx, ry) = ((self.x1 - self.x0) as f32 / 2.0, (self.y1 - self.y0) as f32 / 2.0);
                let dx = (x as f32 + 0.5 - self.x0 as f32 - rx) / rx;
                let dy = (y as f32 + 0.5 - self.y0 as f32 - ry) / ry;
                inside = dx * dx + dy * dy <= 1.0;
            }
            if inside {
                value = 255;
            }
        }
        if self.inverted { 255 - value } else { value }
    }

    /// Whether the canvas pixel is at least half selected.
    pub fn contains(&self, x: i32, y: i32) -> bool {
        self.coverage(x, y) >= 128
    }

    pub fn translated(&self, dx: i32, dy: i32) -> Self {
        Self { x0: self.x0 + dx, y0: self.y0 + dy, x1: self.x1 + dx, y1: self.y1 + dy, ..self.clone() }
    }

    /// Puts back every unselected pixel of `layer` inside `area` (canvas coordinates)
    /// as it was in `before`.
    pub fn keep_outside(&self, layer: &mut Layer, before: &Layer, area: (i32, i32, i32, i32)) {
        let (left, right) = (area.0.max(layer.x), area.2.min(layer.x + layer.width as i32));
        let (top, bottom) = (area.1.max(layer.y), area.3.min(layer.y + layer.height as i32));
        for cy in top..bottom {
            for cx in left..right {
                let cover = self.coverage(cx, cy);
                if cover == 255 {
                    continue;
                }
                let (bx, by) = (cx - before.x, cy - before.y);
                let old = if bx >= 0 && by >= 0 && (bx as u32) < before.width && (by as u32) < before.height {
                    before.get_pixel(bx as u32, by as u32)
                } else {
                    [0; 4]
                };
                let (px, py) = ((cx - layer.x) as u32, (cy - layer.y) as u32);
                let now = layer.get_pixel(px, py);
                let mix = |c: usize| ((u32::from(now[c]) * u32::from(cover) + u32::from(old[c]) * u32::from(255 - cover) + 127) / 255) as u8;
                let value = if cover == 0 { old } else { [mix(0), mix(1), mix(2), mix(3)] };
                layer.set_pixel(px, py, value);
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CanvasSpec {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub background: [u8; 4],
}

impl CanvasSpec {
    pub fn validate(&self) -> Result<()> {
        if !(MIN_CANVAS_DIM..=MAX_CANVAS_DIM).contains(&self.width)
            || !(MIN_CANVAS_DIM..=MAX_CANVAS_DIM).contains(&self.height)
        {
            return Err(PhotoRustError::InvalidCanvasSize {
                width: self.width,
                height: self.height,
            });
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct Layer {
    pub id: String,
    pub name: String,
    pub visible: bool,
    /// A locked layer cannot be painted, moved, transformed or deleted.
    pub locked: bool,
    /// The document's Background layer: while locked it can be painted, not moved or deleted.
    pub background: bool,
    pub opacity: f32,
    pub width: u32,
    pub height: u32,
    /// Canvas position of the buffer's top-left pixel. A layer may extend past the canvas.
    pub x: i32,
    pub y: i32,
    /// RGBA8 row-major pixel buffer (length = width * height * 4)
    pub pixels: Vec<u8>,
    /// Blending options and effects.
    pub style: LayerStyle,
    /// Present on a type layer: the pixels are then only a drawing of this.
    pub text: Option<Box<crate::text::TextData>>,
    /// Hides parts of the layer without erasing them.
    pub mask: Option<Box<crate::mask::Mask>>,
    /// Present on an adjustment layer, which has no pixels and changes what is below it.
    pub adjustment: Option<crate::filters::Filter>,
    /// A group's header row. Its members sit directly below it and name it in `parent`.
    pub group: bool,
    /// A group with a blend mode of its own. When false it is Pass Through.
    pub isolated: bool,
    /// A saved alpha channel: only its mask counts. Never in the layer list.
    pub channel: bool,
    pub parent: Option<String>,
    /// Shows only where the layer below has pixels (a clipping mask).
    pub clipped: bool,
}

impl Layer {
    pub fn new_filled(id: String, name: String, width: u32, height: u32, color: [u8; 4]) -> Self {
        let count = (width as usize) * (height as usize);
        let mut pixels = Vec::with_capacity(count * 4);
        for _ in 0..count {
            pixels.extend_from_slice(&color);
        }
        Self {
            id,
            name,
            visible: true,
            locked: false,
            background: false,
            opacity: 1.0,
            width,
            height,
            x: 0,
            y: 0,
            pixels,
            style: LayerStyle::default(),
            text: None,
            mask: None,
            adjustment: None,
            group: false,
            isolated: false,
            channel: false,
            parent: None,
            clipped: false,
        }
    }

    pub fn new_transparent(id: String, name: String, width: u32, height: u32) -> Self {
        Self::new_filled(id, name, width, height, [0, 0, 0, 0])
    }

    /// Adjustment layers and group headers hold no pixels.
    pub fn is_empty_kind(&self) -> bool {
        self.group || self.channel || self.adjustment.is_some()
    }

    /// The Background is locked in place but can still be painted.
    pub fn pixels_locked(&self) -> bool {
        self.locked && !self.background
    }

    pub fn clear(&mut self, color: [u8; 4]) {
        for chunk in self.pixels.chunks_exact_mut(4) {
            chunk.copy_from_slice(&color);
        }
    }

    pub fn get_pixel(&self, x: u32, y: u32) -> [u8; 4] {
        if x >= self.width || y >= self.height {
            return [0, 0, 0, 0];
        }
        let idx = ((y as usize) * (self.width as usize) + (x as usize)) * 4;
        [
            self.pixels[idx],
            self.pixels[idx + 1],
            self.pixels[idx + 2],
            self.pixels[idx + 3],
        ]
    }

    pub fn set_pixel(&mut self, x: u32, y: u32, color: [u8; 4]) {
        if x >= self.width || y >= self.height {
            return;
        }
        let idx = ((y as usize) * (self.width as usize) + (x as usize)) * 4;
        self.pixels[idx..idx + 4].copy_from_slice(&color);
    }

    pub fn blend_pixel(&mut self, x: u32, y: u32, src: [u8; 4], alpha_scale: f32) {
        if x >= self.width || y >= self.height {
            return;
        }
        let sa = (src[3] as f32 / 255.0) * alpha_scale.clamp(0.0, 1.0);
        if sa <= 0.0001 {
            return;
        }
        let idx = ((y as usize) * (self.width as usize) + (x as usize)) * 4;
        let dr = self.pixels[idx] as f32 / 255.0;
        let dg = self.pixels[idx + 1] as f32 / 255.0;
        let db = self.pixels[idx + 2] as f32 / 255.0;
        let da = self.pixels[idx + 3] as f32 / 255.0;

        let sr = src[0] as f32 / 255.0;
        let sg = src[1] as f32 / 255.0;
        let sb = src[2] as f32 / 255.0;

        let out_a = sa + da * (1.0 - sa);
        if out_a <= 0.0001 {
            self.pixels[idx..idx + 4].copy_from_slice(&[0, 0, 0, 0]);
            return;
        }
        let out_r = (sr * sa + dr * da * (1.0 - sa)) / out_a;
        let out_g = (sg * sa + dg * da * (1.0 - sa)) / out_a;
        let out_b = (sb * sa + db * da * (1.0 - sa)) / out_a;

        self.pixels[idx] = (out_r.clamp(0.0, 1.0) * 255.0).round() as u8;
        self.pixels[idx + 1] = (out_g.clamp(0.0, 1.0) * 255.0).round() as u8;
        self.pixels[idx + 2] = (out_b.clamp(0.0, 1.0) * 255.0).round() as u8;
        self.pixels[idx + 3] = (out_a.clamp(0.0, 1.0) * 255.0).round() as u8;
    }

    pub fn erase_pixel(&mut self, x: u32, y: u32, strength: f32) {
        if x >= self.width || y >= self.height {
            return;
        }
        let idx = ((y as usize) * (self.width as usize) + (x as usize)) * 4;
        let da = self.pixels[idx + 3] as f32 / 255.0;
        let new_a = (da * (1.0 - strength.clamp(0.0, 1.0))).clamp(0.0, 1.0);
        self.pixels[idx + 3] = (new_a * 255.0).round() as u8;
        if self.pixels[idx + 3] == 0 {
            self.pixels[idx] = 0;
            self.pixels[idx + 1] = 0;
            self.pixels[idx + 2] = 0;
        }
    }

    pub fn stamp_brush(
        &mut self,
        cx: f32,
        cy: f32,
        radius: f32,
        color: [u8; 4],
        opacity: f32,
        hardness: f32,
        erase: bool,
    ) -> Option<DirtyRect> {
        if self.width == 0 || self.height == 0 {
            return None;
        }
        let r = radius.max(0.5);
        let r_sq = r * r;
        let x0 = (cx - r).floor().max(0.0) as u32;
        let y0 = (cy - r).floor().max(0.0) as u32;
        let x1 = (cx + r).ceil().min(self.width.saturating_sub(1) as f32) as u32;
        let y1 = (cy + r).ceil().min(self.height.saturating_sub(1) as f32) as u32;
        if x0 > x1 || y0 > y1 {
            return None;
        }
        let hard = hardness.clamp(0.05, 1.0);
        let inv_soft = 1.0 / (1.0 - hard).max(0.0001);
        let op = opacity.clamp(0.0, 1.0);
        let w = self.width as usize;

        let sr = color[0] as f32 / 255.0;
        let sg = color[1] as f32 / 255.0;
        let sb = color[2] as f32 / 255.0;
        let src_a_base = (color[3] as f32 / 255.0) * op;

        for y in y0..=y1 {
            let dy = y as f32 + 0.5 - cy;
            let dy_sq = dy * dy;
            let row = (y as usize) * w;
            for x in x0..=x1 {
                let dx = x as f32 + 0.5 - cx;
                let dist_sq = dx * dx + dy_sq;
                if dist_sq > r_sq {
                    continue;
                }
                let falloff = if hard >= 0.999 {
                    1.0
                } else {
                    let norm = dist_sq.sqrt() / r;
                    if norm <= hard {
                        1.0
                    } else {
                        (1.0 - (norm - hard) * inv_soft).clamp(0.0, 1.0)
                    }
                };
                let idx = (row + x as usize) * 4;
                if erase {
                    let strength = falloff * op;
                    let da = self.pixels[idx + 3] as f32 / 255.0;
                    let new_a = (da * (1.0 - strength)).clamp(0.0, 1.0);
                    let a_u8 = (new_a * 255.0).round() as u8;
                    self.pixels[idx + 3] = a_u8;
                    if a_u8 == 0 {
                        self.pixels[idx] = 0;
                        self.pixels[idx + 1] = 0;
                        self.pixels[idx + 2] = 0;
                    }
                } else {
                    let sa = src_a_base * falloff;
                    if sa <= 0.001 {
                        continue;
                    }
                    let inv_sa = 1.0 - sa;
                    let da = self.pixels[idx + 3] as f32 / 255.0;
                    let out_a = sa + da * inv_sa;
                    if out_a <= 0.0001 {
                        continue;
                    }
                    if da >= 0.999 || sa >= 0.999 {
                        self.pixels[idx] =
                            ((sr * sa + (self.pixels[idx] as f32 / 255.0) * inv_sa)
                                .clamp(0.0, 1.0)
                                * 255.0)
                                .round() as u8;
                        self.pixels[idx + 1] =
                            ((sg * sa + (self.pixels[idx + 1] as f32 / 255.0) * inv_sa)
                                .clamp(0.0, 1.0)
                                * 255.0)
                                .round() as u8;
                        self.pixels[idx + 2] =
                            ((sb * sa + (self.pixels[idx + 2] as f32 / 255.0) * inv_sa)
                                .clamp(0.0, 1.0)
                                * 255.0)
                                .round() as u8;
                        self.pixels[idx + 3] = 255;
                    } else {
                        let dr = self.pixels[idx] as f32 / 255.0;
                        let dg = self.pixels[idx + 1] as f32 / 255.0;
                        let db = self.pixels[idx + 2] as f32 / 255.0;
                        self.pixels[idx] = (((sr * sa + dr * da * inv_sa) / out_a)
                            .clamp(0.0, 1.0)
                            * 255.0)
                            .round() as u8;
                        self.pixels[idx + 1] = (((sg * sa + dg * da * inv_sa) / out_a)
                            .clamp(0.0, 1.0)
                            * 255.0)
                            .round() as u8;
                        self.pixels[idx + 2] = (((sb * sa + db * da * inv_sa) / out_a)
                            .clamp(0.0, 1.0)
                            * 255.0)
                            .round() as u8;
                        self.pixels[idx + 3] = (out_a.clamp(0.0, 1.0) * 255.0).round() as u8;
                    }
                }
            }
        }
        Some(DirtyRect { x0, y0, x1, y1 })
    }

    pub fn draw_stroke(
        &mut self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        radius: f32,
        color: [u8; 4],
        opacity: f32,
        hardness: f32,
        erase: bool,
    ) -> Option<DirtyRect> {
        let dx = x1 - x0;
        let dy = y1 - y0;
        let dist = (dx * dx + dy * dy).sqrt();
        // Scale step nicely so huge brushes remain responsive and smooth.
        let step = (radius * 0.2).max(1.0);
        let steps = (dist / step).ceil().max(1.0) as usize;
        let mut dirty = None;
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            if let Some(d) =
                self.stamp_brush(x0 + dx * t, y0 + dy * t, radius, color, opacity, hardness, erase)
            {
                DirtyRect::merge_into(&mut dirty, d);
            }
        }
        dirty
    }

    pub fn flood_fill(&mut self, sx: u32, sy: u32, fill: [u8; 4], tolerance: u8) -> usize {
        if sx >= self.width || sy >= self.height {
            return 0;
        }
        let target = self.get_pixel(sx, sy);
        if color_distance(target, fill) <= 1 && target[3] == fill[3] {
            return 0;
        }
        let tol = tolerance as i32;
        let w = self.width as usize;
        let h = self.height as usize;
        let mut visited = vec![false; w * h];
        let mut queue = VecDeque::new();
        queue.push_back((sx, sy));
        visited[sy as usize * w + sx as usize] = true;
        let mut changed = 0usize;

        while let Some((x, y)) = queue.pop_front() {
            let cur = self.get_pixel(x, y);
            if color_distance(cur, target) > tol {
                continue;
            }
            self.set_pixel(x, y, fill);
            changed += 1;

            if x > 0 {
                let ni = y as usize * w + (x - 1) as usize;
                if !visited[ni] {
                    visited[ni] = true;
                    queue.push_back((x - 1, y));
                }
            }
            if x + 1 < self.width {
                let ni = y as usize * w + (x + 1) as usize;
                if !visited[ni] {
                    visited[ni] = true;
                    queue.push_back((x + 1, y));
                }
            }
            if y > 0 {
                let ni = (y - 1) as usize * w + x as usize;
                if !visited[ni] {
                    visited[ni] = true;
                    queue.push_back((x, y - 1));
                }
            }
            if y + 1 < self.height {
                let ni = (y + 1) as usize * w + x as usize;
                if !visited[ni] {
                    visited[ni] = true;
                    queue.push_back((x, y + 1));
                }
            }
        }
        changed
    }

    pub fn draw_rect(
        &mut self,
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
        color: [u8; 4],
        filled: bool,
        stroke: u32,
    ) {
        let min_x = x0.min(x1).max(0) as u32;
        let max_x = x0.max(x1).min(self.width.saturating_sub(1) as i32).max(0) as u32;
        let min_y = y0.min(y1).max(0) as u32;
        let max_y = y0.max(y1).min(self.height.saturating_sub(1) as i32).max(0) as u32;
        let s = stroke.max(1);

        for y in min_y..=max_y {
            for x in min_x..=max_x {
                let on_border = x < min_x + s
                    || x + s > max_x
                    || y < min_y + s
                    || y + s > max_y;
                if filled || on_border {
                    self.blend_pixel(x, y, color, 1.0);
                }
            }
        }
    }

    pub fn draw_ellipse(
        &mut self,
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
        color: [u8; 4],
        filled: bool,
        stroke: u32,
    ) {
        let min_x = x0.min(x1).max(0) as u32;
        let max_x = x0.max(x1).min(self.width.saturating_sub(1) as i32).max(0) as u32;
        let min_y = y0.min(y1).max(0) as u32;
        let max_y = y0.max(y1).min(self.height.saturating_sub(1) as i32).max(0) as u32;
        let rx = ((max_x - min_x) as f32 / 2.0).max(0.5);
        let ry = ((max_y - min_y) as f32 / 2.0).max(0.5);
        let cx = min_x as f32 + rx;
        let cy = min_y as f32 + ry;
        let irx = (rx - stroke.max(1) as f32).max(0.0);
        let iry = (ry - stroke.max(1) as f32).max(0.0);

        for y in min_y..=max_y {
            for x in min_x..=max_x {
                let nx = (x as f32 + 0.5 - cx) / rx;
                let ny = (y as f32 + 0.5 - cy) / ry;
                let outer = nx * nx + ny * ny <= 1.0;
                if !outer {
                    continue;
                }
                if filled {
                    self.blend_pixel(x, y, color, 1.0);
                } else if irx > 0.0 && iry > 0.0 {
                    let inx = (x as f32 + 0.5 - cx) / irx;
                    let iny = (y as f32 + 0.5 - cy) / iry;
                    if inx * inx + iny * iny >= 1.0 {
                        self.blend_pixel(x, y, color, 1.0);
                    }
                } else {
                    self.blend_pixel(x, y, color, 1.0);
                }
            }
        }
    }

    pub fn apply_adjustments(&mut self, adj: &Adjustments) {
        let brightness = adj.brightness / 100.0;
        let contrast = ((adj.contrast + 100.0) / 100.0).powi(2);
        let saturation = (adj.saturation + 100.0) / 100.0;
        let (sin, cos) = adj.hue.to_radians().sin_cos();

        for px in self.pixels.chunks_exact_mut(4) {
            if px[3] == 0 {
                continue;
            }
            let mut r = px[0] as f32 / 255.0;
            let mut g = px[1] as f32 / 255.0;
            let mut b = px[2] as f32 / 255.0;

            r = (r - 0.5) * contrast + 0.5 + brightness;
            g = (g - 0.5) * contrast + 0.5 + brightness;
            b = (b - 0.5) * contrast + 0.5 + brightness;

            if adj.hue != 0.0 {
                // Rotate around the gray axis, so grays stay gray.
                let k = (1.0 - cos) * (r + g + b) / 3.0;
                let s = sin / 3f32.sqrt();
                (r, g, b) = (
                    r * cos + (b - g) * s + k,
                    g * cos + (r - b) * s + k,
                    b * cos + (g - r) * s + k,
                );
            }

            let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            if adj.grayscale {
                r = luma;
                g = luma;
                b = luma;
            } else {
                r = luma + (r - luma) * saturation;
                g = luma + (g - luma) * saturation;
                b = luma + (b - luma) * saturation;
            }

            if adj.invert {
                r = 1.0 - r;
                g = 1.0 - g;
                b = 1.0 - b;
            }

            if adj.posterize >= 2 {
                let n = f32::from(adj.posterize - 1);
                let step = |v: f32| (v.clamp(0.0, 1.0) * n).round() / n;
                (r, g, b) = (step(r), step(g), step(b));
            }
            if adj.threshold > 0 {
                let y = (0.2126 * r + 0.7152 * g + 0.0722 * b) * 255.0;
                let v = if y.round() >= f32::from(adj.threshold) { 1.0 } else { 0.0 };
                (r, g, b) = (v, v, v);
            }

            px[0] = (r.clamp(0.0, 1.0) * 255.0).round() as u8;
            px[1] = (g.clamp(0.0, 1.0) * 255.0).round() as u8;
            px[2] = (b.clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    }

    pub fn box_blur(&mut self, radius: u32) {
        let r = radius.clamp(1, 10) as i32;
        let w = self.width as i32;
        let h = self.height as i32;
        let src = self.pixels.clone();

        for y in 0..h {
            for x in 0..w {
                let mut sr = 0u32;
                let mut sg = 0u32;
                let mut sb = 0u32;
                let mut sa = 0u32;
                let mut count = 0u32;
                for ky in (y - r).max(0)..=(y + r).min(h - 1) {
                    for kx in (x - r).max(0)..=(x + r).min(w - 1) {
                        let i = ((ky * w + kx) * 4) as usize;
                        let a = src[i + 3] as u32;
                        sr += src[i] as u32 * a;
                        sg += src[i + 1] as u32 * a;
                        sb += src[i + 2] as u32 * a;
                        sa += a;
                        count += 1;
                    }
                }
                let out = ((y * w + x) * 4) as usize;
                let weight = sa.max(1);
                self.pixels[out] = ((sr + weight / 2) / weight) as u8;
                self.pixels[out + 1] = ((sg + weight / 2) / weight) as u8;
                self.pixels[out + 2] = ((sb + weight / 2) / weight) as u8;
                self.pixels[out + 3] = (sa / count) as u8;
            }
        }
    }

    pub fn flip_horizontal(&mut self) {
        let middle = self.x as f32 + self.width as f32 * 0.5;
        self.transform_text([-1.0, 0.0, 0.0, 1.0, 2.0 * middle, 0.0]);
        let w = self.width as usize;
        let h = self.height as usize;
        for y in 0..h {
            for x in 0..(w / 2) {
                let i = (y * w + x) * 4;
                let j = (y * w + (w - 1 - x)) * 4;
                for c in 0..4 {
                    self.pixels.swap(i + c, j + c);
                }
            }
        }
    }

    pub fn flip_vertical(&mut self) {
        let middle = self.y as f32 + self.height as f32 * 0.5;
        self.transform_text([1.0, 0.0, 0.0, -1.0, 0.0, 2.0 * middle]);
        let w = self.width as usize;
        let h = self.height as usize;
        let row_bytes = w * 4;
        for y in 0..(h / 2) {
            let i = y * row_bytes;
            let j = (h - 1 - y) * row_bytes;
            for c in 0..row_bytes {
                self.pixels.swap(i + c, j + c);
            }
        }
    }

    /// Returns bounding box `(x0, y0, x1, y1)` of non-transparent pixels, or full layer bounds if empty.
    pub fn content_bounds(&self) -> (f32, f32, f32, f32) {
        let mut min_x = self.width;
        let mut min_y = self.height;
        let mut max_x = 0u32;
        let mut max_y = 0u32;
        let mut found = false;
        let w = self.width as usize;
        for y in 0..self.height {
            let row = (y as usize) * w;
            for x in 0..self.width {
                let a = self.pixels[(row + x as usize) * 4 + 3];
                if a > 0 {
                    found = true;
                    min_x = min_x.min(x);
                    min_y = min_y.min(y);
                    max_x = max_x.max(x);
                    max_y = max_y.max(y);
                }
            }
        }
        let (ox, oy) = (self.x as f32, self.y as f32);
        if found {
            (ox + min_x as f32, oy + min_y as f32, ox + (max_x + 1) as f32, oy + (max_y + 1) as f32)
        } else {
            (ox, oy, ox + self.width as f32, oy + self.height as f32)
        }
    }

    /// Resizes the buffer to cover the canvas plus all painted pixels, so nothing
    /// outside the canvas is lost and every canvas pixel can still be painted.
    pub fn fit_to_canvas(&mut self, cw: u32, ch: u32) {
        let (bx0, by0, bx1, by1) = self.content_bounds();
        let (x0, y0) = ((bx0 as i32).min(0), (by0 as i32).min(0));
        let (x1, y1) = ((bx1 as i32).max(cw as i32), (by1 as i32).max(ch as i32));
        self.reframe(x0, y0, x1, y1);
    }

    /// Moves the selected pixels by `(dx, dy)`, leaving transparency behind unless `copy`
    /// is set. The buffer grows if they land outside it.
    pub fn move_selected(&mut self, sel: &Selection, (dx, dy): (i32, i32), copy: bool) {
        let mut moved = Vec::new();
        for y in 0..self.height {
            for x in 0..self.width {
                let pixel = self.get_pixel(x, y);
                let (cx, cy) = (self.x + x as i32, self.y + y as i32);
                if pixel[3] > 0 && sel.contains(cx, cy) {
                    moved.push((cx, cy, pixel));
                }
            }
        }
        if moved.is_empty() || (dx, dy) == (0, 0) {
            return;
        }
        let (mut x0, mut y0) = (self.x, self.y);
        let (mut x1, mut y1) = (self.x + self.width as i32, self.y + self.height as i32);
        for &(cx, cy, _) in &moved {
            (x0, y0) = (x0.min(cx + dx), y0.min(cy + dy));
            (x1, y1) = (x1.max(cx + dx + 1), y1.max(cy + dy + 1));
        }
        self.reframe(x0, y0, x1, y1);
        if !copy {
            for &(cx, cy, _) in &moved {
                self.set_pixel((cx - x0) as u32, (cy - y0) as u32, [0; 4]);
            }
        }
        for (cx, cy, pixel) in moved {
            self.blend_pixel((cx + dx - x0) as u32, (cy + dy - y0) as u32, pixel, 1.0);
        }
    }

    /// Moves the buffer to the canvas-coordinate frame `x0..x1`, `y0..y1`, keeping overlapping pixels.
    pub fn reframe(&mut self, x0: i32, y0: i32, x1: i32, y1: i32) {
        let (w, h) = ((x1 - x0) as u32, (y1 - y0) as u32);
        if (x0, y0, w, h) == (self.x, self.y, self.width, self.height) {
            return;
        }
        let mut pixels = vec![0u8; w as usize * h as usize * 4];
        // Overlap of the old and new frames, in canvas coordinates.
        let (l, r) = (self.x.max(x0), (self.x + self.width as i32).min(x1));
        let (t, b) = (self.y.max(y0), (self.y + self.height as i32).min(y1));
        let row = (r - l).max(0) as usize * 4;
        for cy in t..b {
            let src = ((cy - self.y) as usize * self.width as usize + (l - self.x) as usize) * 4;
            let dst = ((cy - y0) as usize * w as usize + (l - x0) as usize) * 4;
            pixels[dst..dst + row].copy_from_slice(&self.pixels[src..src + row]);
        }
        (self.x, self.y, self.width, self.height, self.pixels) = (x0, y0, w, h, pixels);
    }

    /// Moves the layer. Pixels pushed off the canvas are kept.
    pub fn translate(&mut self, dx: i32, dy: i32, cw: u32, ch: u32) {
        self.shift(dx, dy);
        self.fit_to_canvas(cw, ch);
    }

    /// Scales the layer with the document. Type is redrawn from its outlines.
    pub fn resample(&mut self, kx: f32, ky: f32, cw: u32, ch: u32) {
        if let Some(mask) = &mut self.mask {
            mask.resample(kx, ky);
        }
        if self.is_empty_kind() {
            return;
        }
        if let Some(mut text) = self.text.take() {
            text.matrix = crate::text::then(text.matrix, [kx, 0.0, 0.0, ky, 0.0, 0.0]);
            text.render(self, cw, ch);
            self.text = Some(text);
            return;
        }
        let w = ((self.width as f32 * kx).round() as u32).max(1);
        let h = ((self.height as f32 * ky).round() as u32).max(1);
        let Some(mut source) = image::RgbaImage::from_raw(self.width, self.height, std::mem::take(&mut self.pixels))
        else {
            return;
        };
        // Filter premultiplied colors, or transparent pixels darken the edges.
        for p in source.pixels_mut() {
            let a = u32::from(p.0[3]);
            p.0[..3].iter_mut().for_each(|c| *c = ((u32::from(*c) * a + 127) / 255) as u8);
        }
        let mut scaled = image::imageops::resize(&source, w, h, image::imageops::FilterType::Triangle);
        for p in scaled.pixels_mut() {
            let a = u32::from(p.0[3]);
            if a > 0 {
                p.0[..3].iter_mut().for_each(|c| *c = ((u32::from(*c) * 255 + a / 2) / a).min(255) as u8);
            }
        }
        self.x = (self.x as f32 * kx).round() as i32;
        self.y = (self.y as f32 * ky).round() as i32;
        (self.width, self.height, self.pixels) = (w, h, scaled.into_raw());
    }

    /// Grows the buffer so that it covers the canvas, filling new pixels with `fill`.
    pub fn cover(&mut self, cw: u32, ch: u32, fill: [u8; 4]) {
        if self.is_empty_kind() {
            return;
        }
        if let Some(text) = self.text.take() {
            text.render(self, cw, ch);
            self.text = Some(text);
            return;
        }
        let (x0, y0) = (self.x.min(0), self.y.min(0));
        let w = ((self.x + self.width as i32).max(cw as i32) - x0) as u32;
        let h = ((self.y + self.height as i32).max(ch as i32) - y0) as u32;
        if (x0, y0, w, h) == (self.x, self.y, self.width, self.height) {
            return;
        }
        let mut pixels = fill.repeat(w as usize * h as usize);
        let row = self.width as usize * 4;
        for y in 0..self.height as usize {
            let at = ((y + (self.y - y0) as usize) * w as usize + (self.x - x0) as usize) * 4;
            pixels[at..at + row].copy_from_slice(&self.pixels[y * row..][..row]);
        }
        (self.x, self.y, self.width, self.height, self.pixels) = (x0, y0, w, h, pixels);
    }

    /// Moves the buffer and any type with it, without resizing.
    pub fn shift(&mut self, dx: i32, dy: i32) {
        self.x += dx;
        self.y += dy;
        if let Some(mask) = &mut self.mask {
            mask.x += dx;
            mask.y += dy;
        }
        self.transform_text([1.0, 0.0, 0.0, 1.0, dx as f32, dy as f32]);
    }

    /// Applies a canvas-space change to the type's matrix. The caller redraws or
    /// changes the pixels itself.
    pub fn transform_text(&mut self, change: crate::text::Matrix) {
        if let Some(text) = &mut self.text {
            text.matrix = crate::text::then(text.matrix, change);
        }
    }

    /// Redraws this layer as `src` with its `src_rect` scaled into `dst_rect` (canvas coordinates).
    pub fn transform_from(
        &mut self,
        src: &Layer,
        src_rect: (f32, f32, f32, f32),
        dst_rect: (f32, f32, f32, f32),
        cw: u32,
        ch: u32,
    ) {
        self.transform_rotated(src, src_rect, dst_rect, 0.0, cw, ch);
    }

    /// As `transform_from`, then turned `angle` radians clockwise about the middle of `dst_rect`.
    #[allow(clippy::too_many_arguments)]
    pub fn transform_rotated(
        &mut self,
        src: &Layer,
        src_rect: (f32, f32, f32, f32),
        dst_rect: (f32, f32, f32, f32),
        angle: f32,
        cw: u32,
        ch: u32,
    ) {
        let (sx0, sy0, sx1, sy1) = src_rect;
        let (dx0, dy0, dx1, dy1) = dst_rect;
        let (sw, sh) = ((sx1 - sx0).max(1.0), (sy1 - sy0).max(1.0));
        let (dw, dh) = ((dx1 - dx0).max(1.0), (dy1 - dy0).max(1.0));
        let (mx, my) = ((dx0 + dx1) * 0.5, (dy0 + dy1) * 0.5);
        let (sin, cos) = angle.sin_cos();
        if let Some(text) = &src.text {
            // Type is redrawn from its outlines, so it stays sharp at any size.
            let (kx, ky) = (dw / sw, dh / sh);
            let mut text = text.clone();
            text.matrix = crate::text::then(text.matrix, [kx, 0.0, 0.0, ky, dx0 - kx * sx0, dy0 - ky * sy0]);
            let turn = [cos, sin, -sin, cos, mx - cos * mx + sin * my, my - sin * mx - cos * my];
            text.matrix = crate::text::then(text.matrix, turn);
            text.render(self, cw, ch);
            self.text = Some(text);
            return;
        }
        // The box around the turned rectangle.
        let half_w = ((dx1 - dx0) * cos).abs() * 0.5 + ((dy1 - dy0) * sin).abs() * 0.5;
        let half_h = ((dx1 - dx0) * sin).abs() * 0.5 + ((dy1 - dy0) * cos).abs() * 0.5;
        let (left, right) = ((mx - half_w + 1e-3).floor() as i32, (mx + half_w - 1e-3).ceil() as i32);
        let (top, bottom) = ((my - half_h + 1e-3).floor() as i32, (my + half_h - 1e-3).ceil() as i32);
        let (x0, y0) = (left.min(0), top.min(0));
        let w = (right.max(cw as i32) - x0) as u32;
        let h = (bottom.max(ch as i32) - y0) as u32;
        (self.x, self.y, self.width, self.height) = (x0, y0, w, h);
        self.pixels = vec![0u8; w as usize * h as usize * 4];

        for cy in top..bottom {
            for cx in left..right {
                let (ox, oy) = (cx as f32 + 0.5 - mx, cy as f32 + 0.5 - my);
                let (ux, uy) = (mx + ox * cos + oy * sin, my - ox * sin + oy * cos);
                if ux < dx0 || ux >= dx1 || uy < dy0 || uy >= dy1 {
                    continue;
                }
                let sx = (sx0 + (ux - dx0) / dw * sw).floor() as i32 - src.x;
                let sy = (sy0 + (uy - dy0) / dh * sh).floor() as i32 - src.y;
                if sx >= 0 && sy >= 0 && sx < src.width as i32 && sy < src.height as i32 {
                    self.set_pixel((cx - x0) as u32, (cy - y0) as u32, src.get_pixel(sx as u32, sy as u32));
                }
            }
        }
    }

    /// Converts a dirty rectangle from layer to canvas coordinates, clipped to the canvas.
    pub fn to_canvas_rect(&self, r: DirtyRect, cw: u32, ch: u32) -> Option<DirtyRect> {
        let x0 = (r.x0 as i32 + self.x).max(0);
        let y0 = (r.y0 as i32 + self.y).max(0);
        let x1 = (r.x1 as i32 + self.x).min(cw as i32 - 1);
        let y1 = (r.y1 as i32 + self.y).min(ch as i32 - 1);
        (x0 <= x1 && y0 <= y1).then(|| DirtyRect {
            x0: x0 as u32,
            y0: y0 as u32,
            x1: x1 as u32,
            y1: y1 as u32,
        })
    }

    /// Fills the canvas area only; pixels outside the canvas are kept.
    pub fn fill_canvas(&mut self, color: [u8; 4], cw: u32, ch: u32) {
        for y in 0..ch {
            for x in 0..cw {
                self.set_pixel((x as i32 - self.x) as u32, (y as i32 - self.y) as u32, color);
            }
        }
    }

    /// Flood fill from a canvas point, bounded by the canvas edges.
    pub fn flood_fill_canvas(&mut self, sx: u32, sy: u32, fill: [u8; 4], tol: u8, cw: u32, ch: u32) -> usize {
        let (ox, oy) = ((-self.x) as u32, (-self.y) as u32);
        let mut window = Layer::new_transparent(String::new(), String::new(), cw, ch);
        for y in 0..ch {
            for x in 0..cw {
                window.set_pixel(x, y, self.get_pixel(ox + x, oy + y));
            }
        }
        let changed = window.flood_fill(sx, sy, fill, tol);
        if changed > 0 {
            for y in 0..ch {
                for x in 0..cw {
                    self.set_pixel(ox + x, oy + y, window.get_pixel(x, y));
                }
            }
        }
        changed
    }
}

/// Offset that snaps the span `lo..hi` (either edge or its center) to the start,
/// middle or end of `0..size`. Zero when nothing is within `reach`.
pub fn snap_delta(lo: f32, hi: f32, size: f32, reach: f32) -> f32 {
    let mut best: Option<f32> = None;
    for target in [0.0, size * 0.5, size] {
        for edge in [lo, (lo + hi) * 0.5, hi] {
            let d = target - edge;
            if d.abs() <= reach && best.is_none_or(|b| d.abs() < b.abs()) {
                best = Some(d);
            }
        }
    }
    best.unwrap_or(0.0)
}

/// The canvas start, middle and end positions that the span `lo..hi` lines up with.
pub fn guide_lines(lo: f32, hi: f32, size: f32) -> Vec<f32> {
    [0.0, size * 0.5, size]
        .into_iter()
        .filter(|target| [lo, (lo + hi) * 0.5, hi].iter().any(|edge| (edge - target).abs() <= 0.5))
        .collect()
}

#[derive(Debug, Clone, Default)]
pub struct Adjustments {
    pub brightness: f32, // -100..=100
    pub contrast: f32,   // -100..=100
    pub saturation: f32, // -100..=100
    pub grayscale: bool,
    pub invert: bool,
    pub hue: f32,      // degrees, -180..=180
    pub posterize: u8, // levels per channel, below 2 = off
    pub threshold: u8, // 1..=255, 0 = off
}

impl Adjustments {
    pub fn is_neutral(&self) -> bool {
        self.brightness.abs() < 0.01
            && self.contrast.abs() < 0.01
            && self.saturation.abs() < 0.01
            && !self.grayscale
            && !self.invert
            && self.hue.abs() < 0.01
            && self.posterize < 2
            && self.threshold == 0
    }
}

pub fn color_distance(a: [u8; 4], b: [u8; 4]) -> i32 {
    (a[0] as i32 - b[0] as i32).abs()
        .max((a[1] as i32 - b[1] as i32).abs())
        .max((a[2] as i32 - b[2] as i32).abs())
        .max((a[3] as i32 - b[3] as i32).abs())
}

/// Inclusive pixel bounding box `[x0, y0, x1, y1]` for fast partial recompositing & GPU uploads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DirtyRect {
    pub x0: u32,
    pub y0: u32,
    pub x1: u32,
    pub y1: u32,
}

impl DirtyRect {
    pub fn union(self, other: Self) -> Self {
        Self {
            x0: self.x0.min(other.x0),
            y0: self.y0.min(other.y0),
            x1: self.x1.max(other.x1),
            y1: self.y1.max(other.y1),
        }
    }

    pub fn merge_into(target: &mut Option<Self>, other: Self) {
        *target = Some(match *target {
            Some(existing) => existing.union(other),
            None => other,
        });
    }

    pub fn width(self) -> u32 {
        self.x1.saturating_sub(self.x0) + 1
    }

    pub fn height(self) -> u32 {
        self.y1.saturating_sub(self.y0) + 1
    }
}

/// Flattens visible layers from bottom (index 0) to top into an RGBA8 buffer.
pub fn composite_layers(width: u32, height: u32, layers: &[Layer]) -> Vec<u8> {
    let mut out = vec![0u8; (width as usize) * (height as usize) * 4];
    let all = DirtyRect { x0: 0, y0: 0, x1: width.saturating_sub(1), y1: height.saturating_sub(1) };
    composite_layers_rect(width, height, layers, all, &mut out);
    out
}

/// Visibility and opacity of a layer once its group is taken into account.
pub fn effective(layers: &[Layer], layer: &Layer) -> (bool, f32) {
    let group = layer.parent.as_ref().and_then(|id| layers.iter().find(|l| l.group && l.id == *id));
    group.map_or((layer.visible, layer.opacity), |g| (layer.visible && g.visible, layer.opacity * g.opacity))
}

/// The layer that clips `layers[i]`: the nearest unclipped one below it in the same group.
fn clip_base(layers: &[Layer], i: usize) -> Option<&Layer> {
    let layer = &layers[i];
    if !layer.clipped {
        return None;
    }
    layers[..i].iter().rev().find(|l| !l.clipped && l.parent == layer.parent).filter(|l| !l.is_empty_kind())
}

/// How much of a canvas pixel the clipping base lets through, 0 to 1.
fn clip_cover(base: Option<&Layer>, x: i32, y: i32) -> f32 {
    let Some(base) = base else { return 1.0 };
    let (lx, ly) = (x - base.x, y - base.y);
    if !base.visible || lx < 0 || ly < 0 || lx >= base.width as i32 || ly >= base.height as i32 {
        return 0.0;
    }
    let mask = base.mask.as_deref().filter(|m| !m.disabled).map_or(255, |m| m.coverage(x, y));
    f32::from(base.get_pixel(lx as u32, ly as u32)[3]) / 255.0 * f32::from(mask) / 255.0 * base.opacity
}

/// A copy of a styled layer with its mask and clipping applied to the pixels.
fn flattened(layer: &Layer, opacity: f32, base: Option<&Layer>) -> Layer {
    let mut copy = layer.clone();
    copy.opacity = opacity;
    let mask = copy.mask.take().filter(|m| !m.disabled);
    if mask.is_some() || base.is_some() {
        for (i, px) in copy.pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (x, y) = ((i % layer.width as usize) as i32 + layer.x, (i / layer.width as usize) as i32 + layer.y);
            let cover = mask.as_ref().map_or(255, |m| m.coverage(x, y));
            px[3] = (f32::from(px[3]) * f32::from(cover) / 255.0 * clip_cover(base, x, y)).round() as u8;
        }
    }
    copy
}

/// Runs an adjustment layer over what is already composited inside the box.
fn adjust_rect(
    out: &mut [u8],
    (w, h): (usize, usize),
    (x0, y0, x1, y1): (usize, usize, usize, usize),
    filter: crate::filters::Filter,
    opacity: f32,
    mask: Option<&crate::mask::Mask>,
    base: Option<&Layer>,
) {
    let mut changed = Layer::new_transparent(String::new(), String::new(), (x1 - x0 + 1) as u32, (y1 - y0 + 1) as u32);
    for (y, row) in changed.pixels.chunks_mut((x1 - x0 + 1) * 4).enumerate() {
        row.copy_from_slice(&out[((y0 + y) * w + x0) * 4..][..row.len()]);
    }
    filter.apply_on(&mut changed, (x0, y0), (w, h));
    for (i, new) in changed.pixels.as_chunks::<4>().0.iter().enumerate() {
        let (x, y) = (x0 + i % (x1 - x0 + 1), y0 + i / (x1 - x0 + 1));
        let cover = mask.filter(|m| !m.disabled).map_or(255, |m| m.coverage(x as i32, y as i32));
        let k = opacity * f32::from(cover) / 255.0 * clip_cover(base, x as i32, y as i32);
        // A fill covers clear pixels too; an adjustment leaves the alpha alone.
        if matches!(filter, crate::filters::Filter::GradientFill(..) | crate::filters::Filter::GradientRamp(_)) {
            let cover = k * f32::from(new[3]) / 255.0;
            mix(&mut out[(y * w + x) * 4..][..4], &[new[0], new[1], new[2], 255], cover);
            continue;
        }
        let old = &mut out[(y * w + x) * 4..][..3];
        for c in 0..3 {
            old[c] = (f32::from(old[c]) + (f32::from(new[c]) - f32::from(old[c])) * k).round() as u8;
        }
    }
}

/// Re-composites only `rect` inside an existing full-canvas RGBA8 buffer (`out`).
/// Makes interactive brushing on large canvases (1080p+) virtually instantaneous.
pub fn composite_layers_rect(
    width: u32,
    height: u32,
    layers: &[Layer],
    rect: DirtyRect,
    out: &mut [u8],
) {
    if width == 0 || height == 0 {
        return;
    }
    let w = width as usize;
    let x0 = rect.x0.min(width - 1) as usize;
    let x1 = rect.x1.min(width - 1) as usize;
    let y0 = rect.y0.min(height - 1) as usize;
    let y1 = rect.y1.min(height - 1) as usize;
    if x0 > x1 || y0 > y1 {
        return;
    }

    // Clear dirty region first.
    for y in y0..=y1 {
        let start = (y * w + x0) * 4;
        let end = (y * w + x1 + 1) * 4;
        out[start..end].fill(0);
    }

    let buffered = |g: &Layer| g.isolated || g.opacity < 1.0 || g.mask.as_deref().is_some_and(|m| !m.disabled);
    let size = (width, height);
    for (index, layer) in layers.iter().enumerate() {
        let group = layer.parent.as_ref().and_then(|id| layers.iter().find(|l| l.group && l.id == *id));
        // Members of a buffered group are drawn when its header is reached.
        if group.is_some_and(buffered) {
            continue;
        }
        if !layer.group {
            let (visible, opacity) = effective(layers, layer);
            if visible && opacity > 0.001 {
                draw_layer(out, size, (x0, y0, x1, y1), layer, opacity, clip_base(layers, index));
            }
            continue;
        }
        if !buffered(layer) || !layer.visible || layer.opacity <= 0.001 {
            continue;
        }
        // An isolated group starts from nothing, Pass Through from what is below.
        let mut buffer = if layer.isolated { vec![0; out.len()] } else { out.to_vec() };
        for (i, member) in layers.iter().enumerate() {
            if member.parent.as_deref() == Some(layer.id.as_str()) && member.visible && member.opacity > 0.001 {
                draw_layer(&mut buffer, size, (x0, y0, x1, y1), member, member.opacity, clip_base(layers, i));
            }
        }
        if layer.isolated {
            let mut whole = Layer::new_transparent(String::new(), String::new(), 0, 0);
            (whole.width, whole.height, whole.pixels) = (width, height, buffer);
            (whole.style, whole.mask) = (layer.style.clone(), layer.mask.clone());
            let opacity = layer.opacity;
            draw_layer(out, size, (x0, y0, x1, y1), &whole, opacity, None);
        } else {
            let mask = layer.mask.as_deref().filter(|m| !m.disabled);
            for y in y0..=y1 {
                for x in x0..=x1 {
                    let i = (y * w + x) * 4;
                    let k = layer.opacity * mask.map_or(1.0, |m| f32::from(m.coverage(x as i32, y as i32)) / 255.0);
                    mix(&mut out[i..i + 4], &buffer[i..i + 4], k);
                }
            }
        }
    }
}

/// Moves `old` the fraction `k` of the way to `new`, weighting colors by their alpha.
pub(crate) fn mix(old: &mut [u8], new: &[u8], k: f32) {
    let (a, b) = (f32::from(old[3]) * (1.0 - k), f32::from(new[3]) * k);
    if a + b <= 0.0 {
        old.fill(0);
        return;
    }
    for c in 0..3 {
        old[c] = ((f32::from(old[c]) * a + f32::from(new[c]) * b) / (a + b)).round() as u8;
    }
    old[3] = (a + b).round() as u8;
}

/// Draws one pixel or adjustment layer over what is in `out`, inside the box.
fn draw_layer(
    out: &mut [u8],
    (width, height): (u32, u32),
    (x0, y0, x1, y1): (usize, usize, usize, usize),
    layer: &Layer,
    opacity: f32,
    base: Option<&Layer>,
) {
        let w = width as usize;
        if let Some(filter) = layer.adjustment {
            adjust_rect(out, (w, height as usize), (x0, y0, x1, y1), filter, opacity, layer.mask.as_deref(), base);
            return;
        }
        // Styled layers read their neighbors, so they are always drawn on a full canvas
        // (`ActiveProject::mark_dirty_rect` keeps `rect` full in that case).
        if layer.style != LayerStyle::default() {
            if opacity != layer.opacity || layer.mask.is_some() || base.is_some() {
                composite_styled(out, w, height as usize, &flattened(layer, opacity, base));
            } else {
                composite_styled(out, w, height as usize, layer);
            }
            return;
        }
        let op = opacity.clamp(0.0, 1.0);
        let mask = layer.mask.as_deref().filter(|m| !m.disabled);
        for y in y0..=y1 {
            let ly = y as i32 - layer.y;
            if ly < 0 || ly >= layer.height as i32 {
                continue;
            }
            for x in x0..=x1 {
                let lx = x as i32 - layer.x;
                if lx < 0 || lx >= layer.width as i32 {
                    continue;
                }
                let i = (y * w + x) * 4;
                let li = (ly as usize * layer.width as usize + lx as usize) * 4;
                let a_u8 = layer.pixels[li + 3];
                if a_u8 == 0 {
                    continue;
                }
                let cover = mask.map_or(1.0, |m| f32::from(m.coverage(x as i32, y as i32)) / 255.0);
                let sa = (a_u8 as f32 / 255.0) * op * cover * clip_cover(base, x as i32, y as i32);
                if sa <= 0.001 {
                    continue;
                }
                let da_u8 = out[i + 3];
                if da_u8 == 0 || sa >= 0.999 {
                    out[i] = layer.pixels[li];
                    out[i + 1] = layer.pixels[li + 1];
                    out[i + 2] = layer.pixels[li + 2];
                    out[i + 3] = (sa * 255.0).round() as u8;
                    continue;
                }
                let sr = layer.pixels[li] as f32 / 255.0;
                let sg = layer.pixels[li + 1] as f32 / 255.0;
                let sb = layer.pixels[li + 2] as f32 / 255.0;

                let dr = out[i] as f32 / 255.0;
                let dg = out[i + 1] as f32 / 255.0;
                let db = out[i + 2] as f32 / 255.0;
                let da = da_u8 as f32 / 255.0;

                let inv_sa = 1.0 - sa;
                let oa = sa + da * inv_sa;
                if oa <= 0.0001 {
                    continue;
                }
                let inv_oa = 1.0 / oa;
                out[i] = (((sr * sa + dr * da * inv_sa) * inv_oa).clamp(0.0, 1.0) * 255.0).round()
                    as u8;
                out[i + 1] =
                    (((sg * sa + dg * da * inv_sa) * inv_oa).clamp(0.0, 1.0) * 255.0).round() as u8;
                out[i + 2] =
                    (((sb * sa + db * da * inv_sa) * inv_oa).clamp(0.0, 1.0) * 255.0).round() as u8;
                out[i + 3] = (oa.clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        }
}
