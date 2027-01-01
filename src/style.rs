//! Layer styles: blending options and effects, and how a styled layer is composited.

use serde::{Deserialize, Serialize};

use crate::canvas::Layer;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BlendMode {
    #[default]
    Normal,
    Darken,
    Multiply,
    ColorBurn,
    LinearBurn,
    Lighten,
    Screen,
    ColorDodge,
    LinearDodge,
    Overlay,
    SoftLight,
    HardLight,
    Difference,
    Exclusion,
    Subtract,
    Divide,
    Hue,
    Saturation,
    Color,
    Luminosity,
    DarkerColor,
    LighterColor,
    VividLight,
    LinearLight,
    PinLight,
    HardMix,
    /// Shows each pixel fully or not at all, by chance.
    Dissolve,
}

impl BlendMode {
    pub const ALL: [BlendMode; 27] = {
        use BlendMode::*;
        [
            Normal, Dissolve, Darken, Multiply, ColorBurn, LinearBurn, DarkerColor, Lighten, Screen, ColorDodge,
            LinearDodge, LighterColor, Overlay, SoftLight, HardLight, VividLight, LinearLight, PinLight, HardMix,
            Difference, Exclusion, Subtract, Divide,
            Hue, Saturation, Color, Luminosity,
        ]
    };

    pub fn label(self) -> &'static str {
        use BlendMode::*;
        match self {
            Normal => "Normal",
            Dissolve => "Dissolve",
            Darken => "Darken",
            Multiply => "Multiply",
            ColorBurn => "Color Burn",
            LinearBurn => "Linear Burn",
            Lighten => "Lighten",
            Screen => "Screen",
            ColorDodge => "Color Dodge",
            LinearDodge => "Linear Dodge (Add)",
            Overlay => "Overlay",
            SoftLight => "Soft Light",
            HardLight => "Hard Light",
            Difference => "Difference",
            Exclusion => "Exclusion",
            Subtract => "Subtract",
            Divide => "Divide",
            Hue => "Hue",
            Saturation => "Saturation",
            Color => "Color",
            Luminosity => "Luminosity",
            DarkerColor => "Darker Color",
            LighterColor => "Lighter Color",
            VividLight => "Vivid Light",
            LinearLight => "Linear Light",
            PinLight => "Pin Light",
            HardMix => "Hard Mix",
        }
    }

    /// Blended color of source `s` over backdrop `b` (W3C compositing formulas).
    pub fn apply(self, b: [f32; 3], s: [f32; 3]) -> [f32; 3] {
        use BlendMode::*;
        let each = |f: fn(f32, f32) -> f32| [f(b[0], s[0]), f(b[1], s[1]), f(b[2], s[2])];
        match self {
            Normal | Dissolve => s,
            Darken => each(f32::min),
            Multiply => each(|b, s| b * s),
            ColorBurn => each(|b, s| {
                if b >= 1.0 {
                    1.0
                } else if s <= 0.0 {
                    0.0
                } else {
                    1.0 - ((1.0 - b) / s).min(1.0)
                }
            }),
            LinearBurn => each(|b, s| (b + s - 1.0).max(0.0)),
            Lighten => each(f32::max),
            Screen => each(|b, s| b + s - b * s),
            ColorDodge => each(|b, s| {
                if b <= 0.0 {
                    0.0
                } else if s >= 1.0 {
                    1.0
                } else {
                    (b / (1.0 - s)).min(1.0)
                }
            }),
            LinearDodge => each(|b, s| (b + s).min(1.0)),
            Overlay => each(|b, s| hard_light(s, b)),
            HardLight => each(hard_light),
            SoftLight => each(|b, s| {
                if s <= 0.5 {
                    b - (1.0 - 2.0 * s) * b * (1.0 - b)
                } else {
                    let d = if b <= 0.25 { ((16.0 * b - 12.0) * b + 4.0) * b } else { b.sqrt() };
                    b + (2.0 * s - 1.0) * (d - b)
                }
            }),
            Difference => each(|b, s| (b - s).abs()),
            Exclusion => each(|b, s| b + s - 2.0 * b * s),
            Subtract => each(|b, s| (b - s).max(0.0)),
            Divide => each(|b, s| if s <= 0.0 { 1.0 } else { (b / s).min(1.0) }),
            Hue => set_lum(set_sat(s, sat(b)), lum(b)),
            Saturation => set_lum(set_sat(b, sat(s)), lum(b)),
            Color => set_lum(s, lum(b)),
            Luminosity => set_lum(b, lum(s)),
            DarkerColor => if lum(s) < lum(b) { s } else { b },
            LighterColor => if lum(s) > lum(b) { s } else { b },
            VividLight => each(|b, s| {
                // Color burn below the middle, color dodge above it.
                if s <= 0.5 {
                    if b >= 1.0 { 1.0 } else if s <= 0.0 { 0.0 } else { 1.0 - ((1.0 - b) / (2.0 * s)).min(1.0) }
                } else if b <= 0.0 {
                    0.0
                } else if s >= 1.0 {
                    1.0
                } else {
                    (b / (2.0 - 2.0 * s)).min(1.0)
                }
            }),
            LinearLight => each(|b, s| (b + 2.0 * s - 1.0).clamp(0.0, 1.0)),
            PinLight => each(|b, s| if s <= 0.5 { b.min(2.0 * s) } else { b.max(2.0 * s - 1.0) }),
            HardMix => each(|b, s| if b + s >= 1.0 { 1.0 } else { 0.0 }),
        }
    }
}

fn hard_light(b: f32, s: f32) -> f32 {
    if s <= 0.5 { 2.0 * b * s } else { 1.0 - 2.0 * (1.0 - b) * (1.0 - s) }
}

fn lum(c: [f32; 3]) -> f32 {
    0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]
}

fn sat(c: [f32; 3]) -> f32 {
    c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2])
}

fn set_lum(c: [f32; 3], l: f32) -> [f32; 3] {
    let d = l - lum(c);
    let c = c.map(|v| v + d);
    let (n, x) = (c[0].min(c[1]).min(c[2]), c[0].max(c[1]).max(c[2]));
    c.map(|v| {
        let v = if n < 0.0 { l + (v - l) * l / (l - n) } else { v };
        if x > 1.0 { l + (v - l) * (1.0 - l) / (x - l) } else { v }
    })
}

fn set_sat(c: [f32; 3], s: f32) -> [f32; 3] {
    let (n, x) = (c[0].min(c[1]).min(c[2]), c[0].max(c[1]).max(c[2]));
    if x <= n {
        return [0.0; 3];
    }
    c.map(|v| (v - n) * s / (x - n))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BlendIfChannel {
    #[default]
    Gray,
    Red,
    Green,
    Blue,
}

impl BlendIfChannel {
    pub const ALL: [Self; 4] = [Self::Gray, Self::Red, Self::Green, Self::Blue];

    pub fn label(self) -> &'static str {
        ["Gray", "Red", "Green", "Blue"][self as usize]
    }

    fn value(self, c: [f32; 3]) -> u8 {
        let v = match self {
            Self::Gray => lum(c),
            Self::Red => c[0],
            Self::Green => c[1],
            Self::Blue => c[2],
        };
        (v * 255.0).round() as u8
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum StrokePosition {
    #[default]
    Outside,
    Inside,
    Center,
}

impl StrokePosition {
    pub const ALL: [Self; 3] = [Self::Outside, Self::Inside, Self::Center];

    pub fn label(self) -> &'static str {
        ["Outside", "Inside", "Center"][self as usize]
    }
}

/// The effects that can be drawn, in the order the dialog lists them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectKind {
    Stroke,
    InnerShadow,
    InnerGlow,
    ColorOverlay,
    OuterGlow,
    DropShadow,
}

impl EffectKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Stroke => "Stroke",
            Self::InnerShadow => "Inner Shadow",
            Self::InnerGlow => "Inner Glow",
            Self::ColorOverlay => "Color Overlay",
            Self::OuterGlow => "Outer Glow",
            Self::DropShadow => "Drop Shadow",
        }
    }
}

/// Settings of one effect. Each effect reads only the fields its page shows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Effect {
    pub enabled: bool,
    /// Kept in the list but not drawn (its eye is off).
    pub hidden: bool,
    pub blend: BlendMode,
    pub color: [u8; 3],
    /// 0..=1
    pub opacity: f32,
    /// Degrees, direction the light comes from.
    pub angle: f32,
    /// Shadow offset in pixels.
    pub distance: f32,
    /// 0..=1, how much of `size` is solid before the softening starts.
    pub spread: f32,
    /// Pixels.
    pub size: f32,
    pub position: StrokePosition,
}

impl Default for Effect {
    fn default() -> Self {
        Self {
            enabled: false,
            hidden: false,
            blend: BlendMode::Normal,
            color: [0, 0, 0],
            opacity: 1.0,
            angle: 120.0,
            distance: 5.0,
            spread: 0.0,
            size: 5.0,
            position: StrokePosition::Outside,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LayerStyle {
    pub blend: BlendMode,
    /// Opacity of the layer's own pixels; effects keep their strength.
    pub fill_opacity: f32,
    pub channels: [bool; 3],
    pub blend_if: BlendIfChannel,
    /// `[black, white]` limits of the layer's own values that stay visible.
    pub this_range: [u8; 2],
    /// `[black, white]` limits of the values below that let the layer show.
    pub under_range: [u8; 2],
    pub stroke: Effect,
    pub inner_shadow: Effect,
    pub inner_glow: Effect,
    pub color_overlay: Effect,
    pub outer_glow: Effect,
    pub drop_shadow: Effect,
    /// The eye of the whole effect list is off.
    pub effects_hidden: bool,
}

impl Default for LayerStyle {
    fn default() -> Self {
        let glow = Effect {
            blend: BlendMode::Screen,
            color: [255, 255, 190],
            opacity: 0.75,
            ..Effect::default()
        };
        let shadow = Effect { blend: BlendMode::Multiply, opacity: 0.35, ..Effect::default() };
        Self {
            blend: BlendMode::Normal,
            fill_opacity: 1.0,
            channels: [true; 3],
            blend_if: BlendIfChannel::Gray,
            this_range: [0, 255],
            under_range: [0, 255],
            stroke: Effect { size: 3.0, ..Effect::default() },
            inner_shadow: shadow.clone(),
            inner_glow: glow.clone(),
            color_overlay: Effect { color: [255, 0, 0], ..Effect::default() },
            outer_glow: glow,
            drop_shadow: shadow,
            effects_hidden: false,
        }
    }
}

impl LayerStyle {
    pub fn effect(&self, kind: EffectKind) -> &Effect {
        match kind {
            EffectKind::Stroke => &self.stroke,
            EffectKind::InnerShadow => &self.inner_shadow,
            EffectKind::InnerGlow => &self.inner_glow,
            EffectKind::ColorOverlay => &self.color_overlay,
            EffectKind::OuterGlow => &self.outer_glow,
            EffectKind::DropShadow => &self.drop_shadow,
        }
    }

    pub fn effect_mut(&mut self, kind: EffectKind) -> &mut Effect {
        match kind {
            EffectKind::Stroke => &mut self.stroke,
            EffectKind::InnerShadow => &mut self.inner_shadow,
            EffectKind::InnerGlow => &mut self.inner_glow,
            EffectKind::ColorOverlay => &mut self.color_overlay,
            EffectKind::OuterGlow => &mut self.outer_glow,
            EffectKind::DropShadow => &mut self.drop_shadow,
        }
    }

    /// Whether this effect is on and its eyes are open.
    pub fn draws(&self, e: &Effect) -> bool {
        e.enabled && !e.hidden && !self.effects_hidden
    }

    pub fn has_effects(&self) -> bool {
        [
            &self.stroke,
            &self.inner_shadow,
            &self.inner_glow,
            &self.color_overlay,
            &self.outer_glow,
            &self.drop_shadow,
        ]
        .iter()
        .any(|e| e.enabled)
    }
}

/// Blends `color` with strength `alpha` onto one RGBA pixel.
/// Dissolve turns partial coverage into a scatter of whole pixels, fixed to the canvas position.
fn scatter(alpha: f32, mode: BlendMode, i: usize) -> f32 {
    if mode != BlendMode::Dissolve {
        return alpha;
    }
    let mut n = (i as u32).wrapping_mul(0x9E37_79B1);
    n = (n ^ (n >> 15)).wrapping_mul(0x85EB_CA6B);
    let chance = ((n ^ (n >> 13)) >> 8) as f32 / (1u32 << 24) as f32;
    // In 256 steps, as a PSD stores opacity, so that a saved file scatters the same way.
    if chance < (alpha * 255.0).round() / 255.0 { 1.0 } else { 0.0 }
}

fn put(px: &mut [u8], color: [f32; 3], alpha: f32, mode: BlendMode, channels: [bool; 3]) {
    if alpha <= 0.001 {
        return;
    }
    let da = f32::from(px[3]) / 255.0;
    let d = [px[0], px[1], px[2]].map(|v| f32::from(v) / 255.0);
    let mixed = mode.apply(d, color);
    let out_a = alpha + da * (1.0 - alpha);
    for i in 0..3 {
        if channels[i] {
            let s = (1.0 - da) * color[i] + da * mixed[i];
            let v = (s * alpha + d[i] * da * (1.0 - alpha)) / out_a;
            px[i] = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    }
    px[3] = (out_a.clamp(0.0, 1.0) * 255.0).round() as u8;
}

/// Squared distance to the nearest zero of `f`, along one line (Felzenszwalb-Huttenlocher).
fn distance_line(f: &[f32]) -> Vec<f32> {
    let n = f.len();
    let (mut v, mut z, mut k) = (vec![0usize; n], vec![f32::INFINITY; n + 1], 0usize);
    z[0] = f32::NEG_INFINITY;
    for q in 1..n {
        let cross = |p: usize| {
            ((f[q] + (q * q) as f32) - (f[p] + (p * p) as f32)) / (2.0 * (q - p) as f32)
        };
        let mut s = cross(v[k]);
        while s <= z[k] {
            k -= 1;
            s = cross(v[k]);
        }
        k += 1;
        v[k] = q;
        z[k] = s;
        z[k + 1] = f32::INFINITY;
    }
    k = 0;
    (0..n)
        .map(|q| {
            while z[k + 1] < q as f32 {
                k += 1;
            }
            let d = q as f32 - v[k] as f32;
            d * d + f[v[k]]
        })
        .collect()
}

/// Distance in pixels from every pixel to the nearest pixel where `inside` is true.
fn distance(w: usize, h: usize, inside: impl Fn(usize) -> bool) -> Vec<f32> {
    // Large but finite, so that the line transform stays well defined.
    let mut d: Vec<f32> = (0..w * h).map(|i| if inside(i) { 0.0 } else { 1e12 }).collect();
    for x in 0..w {
        let column: Vec<f32> = (0..h).map(|y| d[y * w + x]).collect();
        for (y, v) in distance_line(&column).into_iter().enumerate() {
            d[y * w + x] = v;
        }
    }
    for row in d.chunks_mut(w) {
        let line = distance_line(row);
        row.copy_from_slice(&line);
    }
    d.iter_mut().for_each(|v| *v = v.sqrt());
    d
}

/// Three box blurs, close to a Gaussian that reaches `size` pixels.
fn blur(mask: &mut [f32], w: usize, h: usize, size: f32) {
    let r = (size / 3.0).round() as usize;
    if r == 0 {
        return;
    }
    let line = |src: &[f32]| -> Vec<f32> {
        let n = src.len();
        let mut sum = vec![0.0f32; n + 1];
        for i in 0..n {
            sum[i + 1] = sum[i] + src[i];
        }
        (0..n)
            .map(|i| (sum[(i + r + 1).min(n)] - sum[i.saturating_sub(r)]) / (2 * r + 1) as f32)
            .collect()
    };
    for _ in 0..3 {
        for row in mask.chunks_mut(w) {
            let out = line(row);
            row.copy_from_slice(&out);
        }
        for x in 0..w {
            let column: Vec<f32> = (0..h).map(|y| mask[y * w + x]).collect();
            for (y, v) in line(&column).into_iter().enumerate() {
                mask[y * w + x] = v;
            }
        }
    }
}

/// Grows the shape of `mask` by `grow` pixels.
fn grown(mask: &[f32], w: usize, h: usize, grow: f32) -> Vec<f32> {
    if grow < 0.5 {
        return mask.to_vec();
    }
    distance(w, h, |i| mask[i] >= 0.5)
        .iter()
        .zip(mask)
        .map(|(d, &a)| (grow + 0.5 - d).clamp(0.0, 1.0).max(a))
        .collect()
}

/// `mask` moved by `(dx, dy)`; pixels with no source become `edge`.
fn shifted(mask: &[f32], w: usize, h: usize, dx: i32, dy: i32, edge: f32) -> Vec<f32> {
    let mut out = vec![edge; w * h];
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            let (sx, sy) = (x - dx, y - dy);
            if sx >= 0 && sy >= 0 && sx < w as i32 && sy < h as i32 {
                out[(y * w as i32 + x) as usize] = mask[(sy * w as i32 + sx) as usize];
            }
        }
    }
    out
}

fn offset(e: &Effect) -> (i32, i32) {
    let a = e.angle.to_radians();
    ((-a.cos() * e.distance).round() as i32, (a.sin() * e.distance).round() as i32)
}

/// Draws `layer` with its style onto `out`, a full canvas of `w` x `h` RGBA pixels.
pub fn composite_styled(out: &mut [u8], w: usize, h: usize, layer: &Layer) {
    let style = &layer.style;
    let opacity = layer.opacity.clamp(0.0, 1.0);

    // The layer's pixels and shape on the canvas, after Blend If.
    let mut color = vec![[0.0f32; 3]; w * h];
    let mut shape = vec![0.0f32; w * h];
    for i in 0..w * h {
        let x = (i % w) as i32 - layer.x;
        let y = (i / w) as i32 - layer.y;
        if x < 0 || y < 0 {
            continue;
        }
        let [r, g, b, a] = layer.get_pixel(x as u32, y as u32);
        if a == 0 {
            continue;
        }
        let c = [r, g, b].map(|v| f32::from(v) / 255.0);
        let within = |v: u8, range: [u8; 2]| v >= range[0] && v <= range[1];
        if !within(style.blend_if.value(c), style.this_range) {
            continue;
        }
        let under = &out[i * 4..i * 4 + 4];
        if under[3] > 0 {
            let u = [under[0], under[1], under[2]].map(|v| f32::from(v) / 255.0);
            if !within(style.blend_if.value(u), style.under_range) {
                continue;
            }
        }
        color[i] = c;
        shape[i] = f32::from(a) / 255.0;
    }

    let channels = style.channels;
    let paint = |out: &mut [u8], e: &Effect, mask: &[f32]| {
        let c = e.color.map(|v| f32::from(v) / 255.0);
        for (i, (px, &m)) in out.as_chunks_mut::<4>().0.iter_mut().zip(mask).enumerate() {
            put(px, c, scatter(m * e.opacity * opacity, e.blend, i), e.blend, channels);
        }
    };

    // Behind the layer: drop shadow, then outer glow.
    for (e, shift) in [(&style.drop_shadow, true), (&style.outer_glow, false)] {
        if !style.draws(e) {
            continue;
        }
        let (dx, dy) = if shift { offset(e) } else { (0, 0) };
        let mut mask = grown(&shifted(&shape, w, h, dx, dy, 0.0), w, h, e.size * e.spread);
        blur(&mut mask, w, h, e.size * (1.0 - e.spread));
        // The layer knocks the effect out of its own area.
        mask.iter_mut().zip(&shape).for_each(|(m, a)| *m *= 1.0 - a);
        paint(out, e, &mask);
    }

    // The layer itself.
    let fill = style.fill_opacity.clamp(0.0, 1.0) * opacity;
    for i in 0..w * h {
        put(&mut out[i * 4..i * 4 + 4], color[i], scatter(shape[i] * fill, style.blend, i), style.blend, channels);
    }

    // Inside the layer: color overlay, inner glow, inner shadow.
    if style.draws(&style.color_overlay) {
        paint(out, &style.color_overlay, &shape);
    }
    for (e, shift) in [(&style.inner_glow, false), (&style.inner_shadow, true)] {
        if !style.draws(e) {
            continue;
        }
        let outside: Vec<f32> = shape.iter().map(|a| 1.0 - a).collect();
        let (dx, dy) = if shift { offset(e) } else { (0, 0) };
        let mut mask = grown(&shifted(&outside, w, h, dx, dy, 1.0), w, h, e.size * e.spread);
        blur(&mut mask, w, h, e.size * (1.0 - e.spread));
        mask.iter_mut().zip(&shape).for_each(|(m, a)| *m *= a);
        paint(out, e, &mask);
    }

    // Stroke on top.
    let e = &style.stroke;
    if style.draws(e) && e.size > 0.0 && shape.iter().any(|&a| a >= 0.5) {
        let to_shape = distance(w, h, |i| shape[i] >= 0.5);
        let to_outside = distance(w, h, |i| shape[i] < 0.5);
        let (out_by, in_by) = match e.position {
            StrokePosition::Outside => (e.size, 0.0),
            StrokePosition::Inside => (0.0, e.size),
            StrokePosition::Center => (e.size / 2.0, e.size / 2.0),
        };
        let mask: Vec<f32> = (0..w * h)
            .map(|i| {
                let (d, limit) = if shape[i] >= 0.5 {
                    (to_outside[i], in_by)
                } else {
                    (to_shape[i], out_by)
                };
                if limit > 0.0 { (limit + 1.0 - d).clamp(0.0, 1.0) } else { 0.0 }
            })
            .collect();
        paint(out, e, &mask);
    }
}
