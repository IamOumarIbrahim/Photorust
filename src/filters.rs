//! Destructive pixel filters and canvas rotation and resizing. No GUI code.
use crate::canvas::Layer;

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq)]
pub enum Filter {
    GaussianBlur(u32),
    BoxBlur(u32),
    UnsharpMask(u32),
    HighPass(u32),
    /// Each channel takes the darkest value within this round radius.
    Minimum(u32),
    Median(u32),
    Mosaic(u32),
    AddNoise(u32),
    Emboss,
    FindEdges,
    Invert,
    Desaturate,
    AutoTone,
    AutoContrast,
    /// Stretches each channel, then evens the midtones to remove a color cast.
    AutoColor,
    /// Angle in degrees and distance in pixels.
    MotionBlur(i16, i16),
    /// Radius in pixels and threshold in levels: smooths flat areas, keeps edges.
    SurfaceBlur(i16, i16),
    /// Amount from 1 to 100, and 0 to spin around the middle or 1 to zoom.
    RadialBlur(i16, i16),
    /// Radius and threshold: a pixel further than this from its median takes it.
    DustAndScratches(i16, i16),
    /// Amount in percent, radius, and reduce noise from 0 to 100: differences
    /// that small are left unsharpened.
    SmartSharpen(i16, i16, i16),
    /// Strength from 1 to 10 and preserve details from 0 to 100.
    ReduceNoise(i16, i16),
    /// A disc-shaped blur of this radius.
    LensBlur(i16),
    /// Degrees of turn at the middle.
    Twirl(i16),
    /// -100 bulges to 100 pinches.
    Pinch(i16),
    /// Height and length of the waves in pixels.
    Ripple(i16, i16),
    /// Distortion and vignette, -100 to 100.
    LensCorrection(i16, i16),
    /// Clouds between two colors.
    Clouds([u8; 3], [u8; 3]),
    /// Input black, gamma in hundredths, input white.
    Levels(u8, u16, u8),
    /// Levels followed by the output black and white.
    LevelsOut(u8, u16, u8, u8, u8),
    /// Output values at inputs 0, 64, 128, 192 and 255.
    Curves([u8; 5]),
    /// Hue in degrees, saturation and lightness in percent.
    HueSaturation(i16, i16, i16),
    /// Brightness and contrast, -100 to 100.
    BrightnessContrast(i16, i16),
    /// Stops in hundredths.
    Exposure(i16),
    /// Red, green and blue shifts, -100 to 100.
    ColorBalance(i16, i16, i16),
    BlackWhite,
    /// Black & White sliders in percent: reds, yellows, greens, cyans, blues, magentas.
    BlackWhiteMix([i16; 6]),
    /// Black & White with Tint on: the same sliders, then the tint color.
    BlackWhiteTint([i16; 6], [u8; 3]),
    /// Photo Filter: filter color, density in percent, preserve luminosity.
    PhotoFilterColor([u8; 3], u8, bool),
    /// Minimum with a radius in tenths of a pixel; true keeps roundness, false squareness.
    MinimumShaped(u32, bool),
    /// A gradient fill: start, end, style, angle in degrees, scale in percent, reverse.
    GradientFill([u8; 3], [u8; 3], crate::gradient::GradientStyle, i16, u16, bool),
    /// A gradient fill with several stops, opacity and dither.
    GradientRamp(crate::gradient::Ramp),
    /// Density of a warming filter in percent; negative cools.
    PhotoFilter(i16),
    /// Temperature, tint, vibrance and saturation, -100 to 100.
    Vibrance(i16, i16, i16, i16),
    /// Exposure in hundredths of a stop; contrast, highlights, shadows, whites
    /// and blacks from -100 to 100.
    Light(i16, i16, i16, i16, i16, i16),
    /// The colors that black and white turn into.
    GradientMap([u8; 3], [u8; 3]),
    /// Amount, size and roughness from 0 to 100.
    Grain(i16, i16, i16),
    /// Temperature, tint, exposure, contrast, highlights, shadows, whites,
    /// blacks, vibrance and saturation, as in Vibrance and Light; then
    /// sharpening (0 to 150) and noise reduction (0 to 100).
    CameraRaw([i16; 12]),
    /// Camera Raw's parametric curve (shadows, darks, lights, highlights) and
    /// color mixer (hue, saturation and luminance for eight colors), -100 to 100.
    CameraRawMix([i16; 4], [[i16; 3]; 8]),
    /// Amount, range and spread (0 to 100), warmth (-100 to 100), direction in
    /// degrees, and 0 for Bloom or 1 for Motion.
    CameraRawGlow([i16; 6]),
    /// A local adjustment. Shape (0 linear, 1 radial), two points in percent of
    /// the layer, feather, invert, then exposure, contrast, temperature and
    /// saturation.
    CameraRawMask([i16; 11]),
    /// The same adjustments by brightness. Lowest and highest tone and feather
    /// in percent, invert, then exposure, contrast, temperature and saturation.
    CameraRawRange([i16; 8]),
    /// The same adjustments by color. Red, green and blue of the picked color,
    /// range in percent, invert, then exposure, contrast, temperature and saturation.
    CameraRawColor([i16; 9]),
}

/// Replaces the layer, whose corner is `at` on the canvas, with the gradient.
fn gradient_fill_over(layer: &mut Layer, at: (usize, usize), canvas: (usize, usize), ramp: &crate::gradient::Ramp) {
    use eframe::egui::{Pos2, Vec2};
    let (cw, ch) = (canvas.0 as f32, canvas.1 as f32);
    let radians = f32::from(ramp.angle).to_radians();
    // 90 degrees runs from the bottom up.
    let dir = Vec2::new(radians.cos(), -radians.sin());
    let half = dir * ((cw * dir.x).abs() + (ch * dir.y).abs()) / 2.0 * f32::from(ramp.scale) / 100.0;
    let centre = Pos2::new(cw / 2.0, ch / 2.0);
    let start = if ramp.style == crate::gradient::GradientStyle::Linear { centre - half } else { centre };
    let gradient = ramp.gradient();
    let w = layer.width as usize;
    for (i, p) in layer.pixels.chunks_exact_mut(4).enumerate() {
        let (x, y) = (at.0 + i % w, at.1 + i / w);
        let mut t = ramp.style.position(start, centre + half, Pos2::new(x as f32 + 0.5, y as f32 + 0.5));
        if ramp.reverse {
            t = 1.0 - t;
        }
        // Dither: up to half a level either way, the same for a given pixel every time.
        let nudge = if ramp.dither {
            let hash = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77);
            (hash.wrapping_mul(0xC2B2_AE3D) >> 24) as f32 / 256.0 - 0.5
        } else {
            0.0
        };
        let color = gradient.sample(t);
        for c in 0..4 {
            p[c] = (color[c] + if c < 3 { nudge } else { 0.0 }).round().clamp(0.0, 255.0) as u8;
        }
    }
}

/// Light from the brightest parts, spread out and screened back over the picture.
fn glow(layer: &mut Layer, [amount, range, spread, warmth, direction, motion]: [i16; 6]) {
    if amount <= 0 {
        return;
    }
    let threshold = 255.0 * (1.0 - f32::from(range) / 100.0);
    let mut light = layer.clone();
    for p in light.pixels.as_chunks_mut::<4>().0 {
        let luma = 0.299 * f32::from(p[0]) + 0.587 * f32::from(p[1]) + 0.114 * f32::from(p[2]);
        if luma < threshold {
            p[..3].fill(0);
        }
        p[3] = 255;
    }
    let radius = (spread.max(2) / 2) as u32;
    if motion == 0 {
        for _ in 0..3 {
            light.box_blur(radius);
        }
    } else {
        // An average along the direction, twice as far as a bloom reaches.
        let angle = f32::from(direction).to_radians();
        let (dx, dy) = (angle.cos(), -angle.sin());
        let (w, h) = (light.width as i32, light.height as i32);
        let from = light.pixels.clone();
        let reach = radius as i32 * 2;
        for (i, p) in light.pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (x, y) = (i as i32 % w, i as i32 / w);
            let mut sum = [0u32; 3];
            for step in -reach..=reach {
                let sx = (x + (dx * step as f32).round() as i32).clamp(0, w - 1);
                let sy = (y + (dy * step as f32).round() as i32).clamp(0, h - 1);
                let at = (sy * w + sx) as usize * 4;
                for c in 0..3 {
                    sum[c] += u32::from(from[at + c]);
                }
            }
            for c in 0..3 {
                p[c] = (sum[c] / (reach as u32 * 2 + 1)) as u8;
            }
        }
    }
    let warm = f32::from(warmth) / 100.0 * 0.5;
    let tint = [1.0 + warm.min(0.0), 1.0 - warm.abs() * 0.3, 1.0 - warm.max(0.0)];
    let k = f32::from(amount) / 100.0;
    for (p, l) in layer.pixels.as_chunks_mut::<4>().0.iter_mut().zip(light.pixels.as_chunks::<4>().0) {
        for c in 0..3 {
            let add = f32::from(l[c]) * tint[c] * k;
            p[c] = (255.0 - (255.0 - f32::from(p[c])) * (255.0 - add) / 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
}

/// The mixer's colors and the hue in degrees at the middle of each.
pub const MIXER: [(&str, f32); 8] = [("Reds", 0.0), ("Oranges", 30.0), ("Yellows", 60.0), ("Greens", 120.0), ("Aquas", 180.0), ("Blues", 240.0), ("Purples", 270.0), ("Magentas", 300.0)];

fn grade(layer: &mut Layer, curve: [i16; 4], mixer: [[i16; 3]; 8]) {
    // The curve first: four overlapping bumps over the tones.
    each_rgb(layer, |_, _, v| {
        let lift: f32 = curve.iter().zip([32.0, 96.0, 160.0, 224.0]).map(|(&amount, centre): (&i16, f32)| f32::from(amount) * 0.48 * (1.0 - (v - centre).abs() / 64.0).max(0.0)).sum();
        v + lift
    });
    if mixer == [[0; 3]; 8] {
        return;
    }
    for p in layer.pixels.as_chunks_mut::<4>().0 {
        let [r, g, b] = [p[0], p[1], p[2]].map(|v| f32::from(v) / 255.0);
        let (high, low) = (r.max(g).max(b), r.min(g).min(b));
        let chroma = high - low;
        if chroma == 0.0 {
            continue;
        }
        let light = (high + low) / 2.0;
        let saturation = chroma / (1.0 - (2.0 * light - 1.0).abs());
        let hue = 60.0 * if high == r { ((g - b) / chroma).rem_euclid(6.0) } else if high == g { (b - r) / chroma + 2.0 } else { (r - g) / chroma + 4.0 };
        // The two colors the hue lies between share it.
        let next = MIXER.iter().position(|m| m.1 > hue).unwrap_or(0);
        let before = (next + 7) % 8;
        let span = (MIXER[next].1 - MIXER[before].1).rem_euclid(360.0);
        let k = (hue - MIXER[before].1).rem_euclid(360.0) / span;
        let [turn, richer, lighter] = [0, 1, 2].map(|i| (f32::from(mixer[before][i]) * (1.0 - k) + f32::from(mixer[next][i]) * k) / 100.0);
        let hue = (hue + turn * 30.0).rem_euclid(360.0);
        let light = (light + lighter * 0.25 * saturation).clamp(0.0, 1.0);
        let saturation = (saturation * (1.0 + richer)).clamp(0.0, 1.0);
        let chroma = (1.0 - (2.0 * light - 1.0).abs()) * saturation;
        let second = chroma * (1.0 - ((hue / 60.0).rem_euclid(2.0) - 1.0).abs());
        let (r, g, b) = match (hue / 60.0) as u32 {
            0 => (chroma, second, 0.0),
            1 => (second, chroma, 0.0),
            2 => (0.0, chroma, second),
            3 => (0.0, second, chroma),
            4 => (second, 0.0, chroma),
            _ => (chroma, 0.0, second),
        };
        for (out, v) in p.iter_mut().zip([r, g, b]) {
            *out = ((v + light - chroma / 2.0) * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
}

/// `color` moved to the lightness `light` (0 to 255), as the Color blend mode does.
fn with_lightness(color: [u8; 3], light: f32) -> [u8; 3] {
    let luma = |c: [f32; 3]| 0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2];
    let c = color.map(f32::from);
    let mut out = c.map(|v| v + light - luma(c));
    // Channels pushed out of range are pulled toward the gray of that lightness.
    let (low, high) = (out.into_iter().fold(f32::MAX, f32::min), out.into_iter().fold(f32::MIN, f32::max));
    if low < 0.0 {
        out = out.map(|v| light + (v - light) * light / (light - low));
    }
    if high > 255.0 {
        out = out.map(|v| light + (v - light) * (255.0 - light) / (high - light));
    }
    out.map(|v| v.round().clamp(0.0, 255.0) as u8)
}

impl Filter {
    /// Listed in the Filter menu, so Last Filter repeats it.
    pub fn in_filter_menu(self) -> bool {
        use Filter::*;
        matches!(self, GaussianBlur(_) | BoxBlur(_) | MotionBlur(..) | SurfaceBlur(..) | RadialBlur(..) | DustAndScratches(..) | SmartSharpen(..) | ReduceNoise(..) | LensBlur(_) | Twirl(_) | Pinch(_) | Ripple(..) | LensCorrection(..) | Clouds(..) | UnsharpMask(_) | HighPass(_) | Minimum(_) | MinimumShaped(..) | Median(_) | Mosaic(_) | AddNoise(_) | Emboss | FindEdges)
    }

    pub fn label(self) -> &'static str {
        match self {
            Filter::GaussianBlur(_) => "Gaussian Blur",
            Filter::BoxBlur(_) => "Box Blur",
            Filter::UnsharpMask(_) => "Unsharp Mask",
            Filter::HighPass(_) => "High Pass",
            Filter::Minimum(_) | Filter::MinimumShaped(..) => "Minimum",
            Filter::Median(_) => "Median",
            Filter::Mosaic(_) => "Mosaic",
            Filter::AddNoise(_) => "Add Noise",
            Filter::Emboss => "Emboss",
            Filter::FindEdges => "Find Edges",
            Filter::Invert => "Invert",
            Filter::Desaturate => "Desaturate",
            Filter::AutoTone => "Auto Tone",
            Filter::AutoContrast => "Auto Contrast",
            Filter::AutoColor => "Auto Color",
            Filter::MotionBlur(..) => "Motion Blur",
            Filter::SurfaceBlur(..) => "Surface Blur",
            Filter::RadialBlur(..) => "Radial Blur",
            Filter::DustAndScratches(..) => "Dust and Scratches",
            Filter::SmartSharpen(..) => "Smart Sharpen",
            Filter::ReduceNoise(..) => "Reduce Noise",
            Filter::LensBlur(_) => "Lens Blur",
            Filter::Twirl(_) => "Twirl",
            Filter::Pinch(_) => "Pinch",
            Filter::Ripple(..) => "Ripple",
            Filter::LensCorrection(..) => "Lens Correction",
            Filter::Clouds(..) => "Clouds",
            Filter::Levels(..) | Filter::LevelsOut(..) => "Levels",
            Filter::Curves(_) => "Curves",
            Filter::HueSaturation(..) => "Hue/Saturation",
            Filter::BrightnessContrast(..) => "Brightness/Contrast",
            Filter::Exposure(_) => "Exposure",
            Filter::ColorBalance(..) => "Color Balance",
            Filter::BlackWhite | Filter::BlackWhiteMix(_) | Filter::BlackWhiteTint(..) => "Black & White",
            Filter::GradientFill(..) | Filter::GradientRamp(_) => "Gradient Fill",
            Filter::PhotoFilter(_) | Filter::PhotoFilterColor(..) => "Photo Filter",
            Filter::Vibrance(..) => "Color and Vibrance",
            Filter::Light(..) => "Light",
            Filter::GradientMap(..) => "Gradient Map",
            Filter::Grain(..) => "Grain",
            Filter::CameraRaw(_) => "Camera Raw",
            Filter::CameraRawMix(..) => "Camera Raw Curve and Mixer",
            Filter::CameraRawGlow(_) => "Camera Raw Glow",
            Filter::CameraRawMask(_) => "Camera Raw Mask",
            Filter::CameraRawRange(_) => "Camera Raw Range Mask",
            Filter::CameraRawColor(_) => "Camera Raw Color Mask",
        }
    }

    /// Photoshop's starting values for the adjustments with their own controls.
    pub const BLACK_WHITE: Filter = Filter::BlackWhiteMix([40, 60, 40, 60, 20, 80]);
    pub const TINT: [u8; 3] = [225, 211, 179];
    pub const PHOTO_FILTER: Filter = Filter::PhotoFilterColor([236, 138, 0], 25, true);
    pub const MINIMUM: Filter = Filter::MinimumShaped(10, true);

    pub fn gradient_fill(from: [u8; 3], to: [u8; 3]) -> Filter {
        Filter::GradientRamp(crate::gradient::Ramp::two(from, to))
    }

    pub fn has_dialog(self) -> bool {
        self.setting().is_some() || !self.clone().fields().is_empty() || matches!(self, Filter::Levels(..) | Filter::LevelsOut(..) | Filter::Curves(_) | Filter::HueSaturation(..) | Filter::MinimumShaped(..) | Filter::GradientFill(..) | Filter::GradientRamp(_) | Filter::PhotoFilterColor(..) | Filter::CameraRawMix(..) | Filter::CameraRawGlow(_) | Filter::CameraRawMask(_) | Filter::CameraRawRange(_) | Filter::CameraRawColor(_))
    }

    /// The sliders of the adjustments that are plain numbers: name, value, lowest, highest.
    pub fn fields(&mut self) -> Vec<(&'static str, &mut i16, i16, i16)> {
        let full = |name, value| (name, value, -100, 100);
        match self {
            Filter::MotionBlur(a, d) => vec![("Angle", a, -180, 180), ("Distance", d, 1, 500)],
            Filter::SurfaceBlur(r, t) => vec![("Radius", r, 1, 20), ("Threshold", t, 2, 255)],
            Filter::RadialBlur(a, z) => vec![("Amount", a, 1, 100), ("Zoom (0 spin, 1 zoom)", z, 0, 1)],
            Filter::DustAndScratches(r, t) => vec![("Radius", r, 1, 8), ("Threshold", t, 0, 255)],
            Filter::SmartSharpen(a, r, n) => vec![("Amount %", a, 1, 500), ("Radius", r, 1, 20), ("Reduce Noise", n, 0, 100)],
            Filter::ReduceNoise(s, d) => vec![("Strength", s, 1, 10), ("Preserve Details", d, 0, 100)],
            Filter::LensBlur(r) => vec![("Radius", r, 1, 50)],
            Filter::Twirl(a) => vec![("Angle", a, -999, 999)],
            Filter::Pinch(a) => vec![full("Amount", a)],
            Filter::Ripple(a, s) => vec![("Amount", a, 1, 100), ("Size", s, 4, 500)],
            Filter::LensCorrection(d, v) => vec![full("Distortion", d), full("Vignette", v)],
            Filter::BrightnessContrast(b, c) => vec![full("Brightness", b), full("Contrast", c)],
            Filter::Exposure(e) => vec![("Exposure ×100", e, -500, 500)],
            Filter::ColorBalance(r, g, b) => vec![full("Cyan / Red", r), full("Magenta / Green", g), full("Yellow / Blue", b)],
            Filter::PhotoFilter(d) => vec![full("Cool / Warm", d)],
            Filter::Vibrance(t, i, v, s) => vec![full("Temperature", t), full("Tint", i), full("Vibrance", v), full("Saturation", s)],
            Filter::Light(e, c, h, s, w, b) => vec![("Exposure ×100", e, -500, 500), full("Contrast", c), full("Highlights", h), full("Shadows", s), full("Whites", w), full("Blacks", b)],
            Filter::Grain(a, s, r) => vec![("Amount", a, 0, 100), ("Size", s, 0, 100), ("Roughness", r, 0, 100)],
            Filter::CameraRaw(v) => {
                let names = ["Temperature", "Tint", "Exposure ×100", "Contrast", "Highlights", "Shadows", "Whites", "Blacks", "Vibrance", "Saturation", "Sharpening", "Noise Reduction"];
                let range = |i| match i {
                    2 => (-500, 500),
                    10 => (0, 150),
                    11 => (0, 100),
                    _ => (-100, 100),
                };
                names.into_iter().zip(v.iter_mut()).enumerate().map(|(i, (n, v))| (n, v, range(i).0, range(i).1)).collect()
            }
            Filter::CameraRawMask(v) => {
                let names = [("Shape", 0, 1), ("Start X %", 0, 100), ("Start Y %", 0, 100), ("End X %", 0, 100), ("End Y %", 0, 100), ("Feather", 0, 100), ("Invert", 0, 1), ("Exposure ×100", -500, 500), ("Contrast", -100, 100), ("Temperature", -100, 100), ("Saturation", -100, 100)];
                names.into_iter().zip(v.iter_mut()).map(|((n, low, high), v)| (n, v, low, high)).collect()
            }
            Filter::CameraRawRange(v) => {
                let names = [("Darkest %", 0, 100), ("Lightest %", 0, 100), ("Feather", 0, 100), ("Invert", 0, 1), ("Exposure ×100", -500, 500), ("Contrast", -100, 100), ("Temperature", -100, 100), ("Saturation", -100, 100)];
                names.into_iter().zip(v.iter_mut()).map(|((n, low, high), v)| (n, v, low, high)).collect()
            }
            Filter::CameraRawColor(v) => {
                let names = [("Red", 0, 255), ("Green", 0, 255), ("Blue", 0, 255), ("Range", 1, 100), ("Invert", 0, 1), ("Exposure ×100", -500, 500), ("Contrast", -100, 100), ("Temperature", -100, 100), ("Saturation", -100, 100)];
                names.into_iter().zip(v.iter_mut()).map(|((n, low, high), v)| (n, v, low, high)).collect()
            }
            Filter::BlackWhiteMix(m) | Filter::BlackWhiteTint(m, _) => ["Reds", "Yellows", "Greens", "Cyans", "Blues", "Magentas"].into_iter().zip(m.iter_mut()).map(|(n, v)| (n, v, -200, 300)).collect(),
            _ => Vec::new(),
        }
    }

    /// The single setting: its name, value and range. `None` when the filter has none.
    pub fn setting(self) -> Option<(&'static str, u32, u32, u32)> {
        match self {
            Filter::GaussianBlur(v) | Filter::BoxBlur(v) | Filter::HighPass(v) => Some(("Radius", v, 1, 100)),
            Filter::UnsharpMask(v) => Some(("Amount %", v, 1, 500)),
            Filter::Minimum(v) => Some(("Radius", v, 1, 20)),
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
            Filter::Minimum(_) => Filter::Minimum(v),
            Filter::Mosaic(_) => Filter::Mosaic(v),
            Filter::AddNoise(_) => Filter::AddNoise(v),
            other => other,
        }
    }

    /// Changes the colors of `layer`. Filters other than blur and mosaic keep its alpha.
    pub fn apply(self, layer: &mut Layer) {
        self.apply_at(layer, (0, 0));
    }

    /// `at` is where the layer's first pixel sits on the canvas, so that grain
    /// stays put when only a part is redrawn.
    pub fn apply_at(self, layer: &mut Layer, at: (usize, usize)) {
        self.apply_on(layer, at, (layer.width as usize, layer.height as usize));
    }

    /// As `apply_at`, on a canvas of the given size, which a gradient fill spans.
    pub fn apply_on(self, layer: &mut Layer, at: (usize, usize), canvas: (usize, usize)) {
        let (w, h) = (layer.width as usize, layer.height as usize);
        match self {
            Filter::MotionBlur(angle, distance) => motion(layer, f32::from(angle), i32::from(distance)),
            Filter::BoxBlur(r) => layer.box_blur(r),
            Filter::LensBlur(r) => crate::filters_more::lens_blur(layer, i32::from(r.clamp(1, 50))),
            Filter::Twirl(a) => crate::filters_more::twirl(layer, f32::from(a)),
            Filter::Pinch(a) => crate::filters_more::pinch(layer, f32::from(a.clamp(-100, 100))),
            Filter::Ripple(a, s) => crate::filters_more::ripple(layer, f32::from(a), f32::from(s.clamp(4, 500))),
            Filter::LensCorrection(d, v) => crate::filters_more::lens_correction(layer, f32::from(d.clamp(-100, 100)), f32::from(v.clamp(-100, 100))),
            Filter::Clouds(a, b) => crate::filters_more::clouds(layer, a, b),
            Filter::SmartSharpen(amount, r, noise) => {
                let soft = blurred(layer, r.clamp(1, 20) as u32);
                let (amount, floor) = (f32::from(amount) / 100.0, f32::from(noise) / 5.0);
                each_rgb(layer, |i, c, v| {
                    let detail = v - f32::from(soft[i * 4 + c]);
                    if detail.abs() > floor { v + detail * amount } else { v }
                });
            }
            Filter::ReduceNoise(strength, detail) => {
                let mut smooth = layer.clone();
                surface(&mut smooth, 3, 2.0 + f32::from(100 - detail.clamp(0, 100)) / 4.0);
                let share = f32::from(strength.clamp(1, 10)) / 10.0;
                each_rgb(layer, |i, c, v| v + (f32::from(smooth.pixels[i * 4 + c]) - v) * share);
            }
            Filter::SurfaceBlur(r, t) => surface(layer, i32::from(r.clamp(1, 20)), f32::from(t.clamp(2, 255))),
            Filter::RadialBlur(amount, zoom) => radial(layer, f32::from(amount.clamp(1, 100)), zoom != 0),
            Filter::DustAndScratches(r, t) => {
                let mut median = layer.clone();
                Filter::Median(r.clamp(1, 8) as u32).apply(&mut median);
                let limit = f32::from(t);
                each_rgb(layer, |i, c, v| {
                    let m = f32::from(median.pixels[i * 4 + c]);
                    if (v - m).abs() > limit { m } else { v }
                });
            }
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
            Filter::Minimum(r) => {
                let src = layer.pixels.clone();
                let r = r as isize;
                let disc: Vec<(isize, isize)> = (-r..=r).flat_map(|dy| (-r..=r).map(move |dx| (dx, dy))).filter(|(dx, dy)| dx * dx + dy * dy <= r * r).collect();
                each_rgb(layer, |i, c, v| {
                    let (x, y) = ((i % w) as isize, (i / w) as isize);
                    disc.iter().fold(v, |low, (dx, dy)| {
                        let (xx, yy) = (x + dx, y + dy);
                        if xx < 0 || yy < 0 || xx >= w as isize || yy >= h as isize {
                            return low;
                        }
                        low.min(f32::from(src[(yy as usize * w + xx as usize) * 4 + c]))
                    })
                });
            }
            Filter::BlackWhiteTint(mix, tint) => {
                Filter::BlackWhiteMix(mix).apply_on(layer, at, canvas);
                for p in layer.pixels.chunks_exact_mut(4) {
                    let gray = f32::from(p[0]);
                    p[..3].copy_from_slice(&with_lightness(tint, gray));
                }
            }
            Filter::BlackWhiteMix(mix) => {
                for p in layer.pixels.chunks_exact_mut(4) {
                    let mut order = [0, 1, 2];
                    order.sort_by_key(|&c| std::cmp::Reverse(p[c]));
                    let [max, mid, min] = order.map(|c| f32::from(p[c]));
                    // The strongest channel names the primary, the weakest the secondary.
                    let primary = f32::from(mix[order[0] * 2]);
                    let secondary = f32::from(mix[[3, 5, 1][order[2]]]);
                    let gray = min + ((mid - min) * secondary + (max - mid) * primary) / 100.0;
                    p[..3].fill(gray.round().clamp(0.0, 255.0) as u8);
                }
            }
            Filter::MinimumShaped(tenths, round) => {
                let radius = tenths as f32 / 10.0;
                let low = minimum(layer, radius.floor() as isize, round);
                let high = minimum(layer, radius.ceil() as isize, round);
                let part = radius.fract();
                each_rgb(layer, |i, c, _| {
                    let (a, b) = (f32::from(low[i * 4 + c]), f32::from(high[i * 4 + c]));
                    a + (b - a) * part
                });
            }
            Filter::GradientFill(from, to, style, angle, scale, reverse) => {
                let plain = crate::gradient::Ramp { style, angle, scale, reverse, ..crate::gradient::Ramp::two(from, to) };
                gradient_fill_over(layer, at, canvas, &plain);
            }
            Filter::GradientRamp(ramp) => gradient_fill_over(layer, at, canvas, &ramp),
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
            Filter::Levels(black, gamma, white) => {
                let (low, span) = (f32::from(black), (f32::from(white) - f32::from(black)).max(1.0));
                let power = 100.0 / f32::from(gamma.max(1));
                each_rgb(layer, |_, _, v| ((v - low) / span).clamp(0.0, 1.0).powf(power) * 255.0);
            }
            Filter::LevelsOut(black, gamma, white, out_black, out_white) => {
                Filter::Levels(black, gamma, white).apply(layer);
                let (low, span) = (f32::from(out_black), f32::from(out_white) - f32::from(out_black));
                each_rgb(layer, |_, _, v| low + v / 255.0 * span);
            }
            Filter::Curves(points) => {
                let table = curve(points);
                each_rgb(layer, |_, _, v| f32::from(table[v as usize]));
            }
            Filter::HueSaturation(hue, saturation, lightness) => {
                for p in layer.pixels.chunks_exact_mut(4) {
                    let rgb = [p[0], p[1], p[2]].map(|v| f32::from(v) / 255.0);
                    let (max, min) = (rgb[0].max(rgb[1]).max(rgb[2]), rgb[0].min(rgb[1]).min(rgb[2]));
                    let (d, mut l) = (max - min, (max + min) / 2.0);
                    let mut s = if d == 0.0 { 0.0 } else { d / (1.0 - (2.0 * l - 1.0).abs()) };
                    let sector = if d == 0.0 {
                        0.0
                    } else if max == rgb[0] {
                        ((rgb[1] - rgb[2]) / d).rem_euclid(6.0)
                    } else if max == rgb[1] {
                        (rgb[2] - rgb[0]) / d + 2.0
                    } else {
                        (rgb[0] - rgb[1]) / d + 4.0
                    };
                    let h = (sector * 60.0 + f32::from(hue)).rem_euclid(360.0);
                    s = (s * (1.0 + f32::from(saturation) / 100.0)).clamp(0.0, 1.0);
                    let shift = f32::from(lightness) / 100.0;
                    l = if shift > 0.0 { l + (1.0 - l) * shift } else { l * (1.0 + shift) };
                    let chroma = (1.0 - (2.0 * l - 1.0).abs()) * s;
                    for (value, n) in p.iter_mut().zip([0.0, 8.0, 4.0]) {
                        let k = (n + h / 30.0) % 12.0;
                        let part = l - chroma / 2.0 * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0);
                        *value = (part * 255.0).round().clamp(0.0, 255.0) as u8;
                    }
                }
            }
            Filter::BrightnessContrast(b, c) => {
                let slope = (100.0 + f32::from(c)) / 100.0;
                each_rgb(layer, |_, _, v| (v - 127.5) * slope + 127.5 + f32::from(b) * 1.5);
            }
            Filter::Exposure(e) => {
                let gain = 2f32.powf(f32::from(e) / 100.0);
                each_rgb(layer, |_, _, v| v * gain);
            }
            Filter::ColorBalance(r, g, b) => each_rgb(layer, |_, c, v| v + f32::from([r, g, b][c])),
            Filter::PhotoFilter(d) => {
                let k = f32::from(d) / 100.0;
                each_rgb(layer, |_, c, v| v + k * [40.0, 8.0, -40.0][c]);
            }
            Filter::PhotoFilterColor(color, density, preserve) => {
                let d = f32::from(density) / 100.0;
                let luma = |p: [f32; 3]| 0.299 * p[0] + 0.587 * p[1] + 0.114 * p[2];
                for p in layer.pixels.chunks_exact_mut(4) {
                    let old: [f32; 3] = std::array::from_fn(|c| f32::from(p[c]));
                    let mut new: [f32; 3] = std::array::from_fn(|c| old[c] * (1.0 - d + d * f32::from(color[c]) / 255.0));
                    if preserve {
                        let lift = luma(old) - luma(new);
                        new = new.map(|v| v + lift);
                    }
                    for (out, v) in p.iter_mut().zip(new) {
                        *out = v.round().clamp(0.0, 255.0) as u8;
                    }
                }
            }
            Filter::BlackWhite => {
                for p in layer.pixels.chunks_exact_mut(4) {
                    let light = (0.299 * f32::from(p[0]) + 0.587 * f32::from(p[1]) + 0.114 * f32::from(p[2])).round() as u8;
                    p[..3].fill(light);
                }
            }
            Filter::Vibrance(temperature, tint, vibrance, saturation) => {
                let (t, i) = (f32::from(temperature) * 0.4, f32::from(tint) * 0.4);
                for p in layer.pixels.chunks_exact_mut(4) {
                    let shift = [t + i * 0.5, -i, -t + i * 0.5];
                    let rgb: [f32; 3] = std::array::from_fn(|c| (f32::from(p[c]) + shift[c]).clamp(0.0, 255.0));
                    let (max, min) = (rgb[0].max(rgb[1]).max(rgb[2]), rgb[0].min(rgb[1]).min(rgb[2]));
                    let luma = 0.299 * rgb[0] + 0.587 * rgb[1] + 0.114 * rgb[2];
                    // Vibrance works most on the dull colors, saturation on all alike.
                    let dull = 1.0 - (max - min) / 255.0;
                    let k = (1.0 + f32::from(saturation) / 100.0) * (1.0 + f32::from(vibrance) / 100.0 * dull);
                    for (out, v) in p.iter_mut().zip(rgb) {
                        *out = (luma + (v - luma) * k).round().clamp(0.0, 255.0) as u8;
                    }
                }
            }
            Filter::Light(exposure, contrast, highlights, shadows, whites, blacks) => {
                let gain = 2f32.powf(f32::from(exposure) / 100.0);
                let slope = (100.0 + f32::from(contrast)) / 100.0;
                let [h, s, wh, bl] = [highlights, shadows, whites, blacks].map(|v| f32::from(v) / 100.0);
                each_rgb(layer, |_, _, v| {
                    let n = ((v * gain - 127.5) * slope + 127.5).clamp(0.0, 255.0) / 255.0;
                    let dark = 1.0 - n;
                    // Each control is strongest in its own part of the range.
                    (n + s * n * dark * dark + h * n * n * dark + 0.25 * (wh * n * n * n + bl * dark * dark * dark)) * 255.0
                });
            }
            Filter::GradientMap(from, to) => {
                for p in layer.pixels.chunks_exact_mut(4) {
                    let t = (0.299 * f32::from(p[0]) + 0.587 * f32::from(p[1]) + 0.114 * f32::from(p[2])) / 255.0;
                    for c in 0..3 {
                        p[c] = (f32::from(from[c]) + (f32::from(to[c]) - f32::from(from[c])) * t).round() as u8;
                    }
                }
            }
            Filter::Grain(amount, size, roughness) => {
                let cell = 1 + size.max(0) as usize / 25;
                let rough = f32::from(roughness) / 100.0;
                // A fixed hash of the position, from -1 to 1.
                let noise = |x: usize, y: usize| {
                    let mut v = (x as u32).wrapping_mul(374_761_393) ^ (y as u32).wrapping_mul(668_265_263);
                    v = (v ^ (v >> 13)).wrapping_mul(1_274_126_177);
                    ((v ^ (v >> 16)) % 2001) as f32 / 1000.0 - 1.0
                };
                each_rgb(layer, |i, _, v| {
                    let (x, y) = (at.0 + i % w, at.1 + i / w);
                    let n = noise(x / cell, y / cell) * (1.0 - rough) + noise(x, y) * rough;
                    v + n * f32::from(amount) * 0.6
                });
            }
            // White balance first, then the tones, then the strength of the colors.
            Filter::CameraRaw([temperature, tint, exposure, contrast, highlights, shadows, whites, blacks, vibrance, saturation, sharpening, noise]) => {
                Filter::Vibrance(temperature, tint, 0, 0).apply(layer);
                Filter::Light(exposure, contrast, highlights, shadows, whites, blacks).apply(layer);
                Filter::Vibrance(0, 0, vibrance, saturation).apply(layer);
                // Noise goes before sharpening, so that specks are not sharpened.
                if noise > 0 {
                    let mut smooth = layer.clone();
                    Filter::Median(1).apply(&mut smooth);
                    let k = f32::from(noise) / 100.0;
                    each_rgb(layer, |i, c, v| v + (f32::from(smooth.pixels[i * 4 + c]) - v) * k);
                }
                if sharpening > 0 {
                    Filter::UnsharpMask(sharpening as u32).apply(layer);
                }
            }
            Filter::CameraRawMix(curve, mixer) => grade(layer, curve, mixer),
            Filter::CameraRawGlow(v) => glow(layer, v),
            Filter::CameraRawMask(v) => local(layer, v),
            Filter::CameraRawRange(v) => range(layer, v),
            Filter::CameraRawColor(v) => color_range(layer, v),
            Filter::Invert => each_rgb(layer, |_, _, v| 255.0 - v),
            Filter::Desaturate => {
                for p in layer.pixels.chunks_exact_mut(4) {
                    let light = (u16::from(p[0].max(p[1]).max(p[2])) + u16::from(p[0].min(p[1]).min(p[2]))).div_ceil(2) as u8;
                    p[..3].fill(light);
                }
            }
            Filter::AutoTone | Filter::AutoContrast | Filter::AutoColor => {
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
                if self == Filter::AutoColor {
                    neutral_midtones(layer);
                }
            }
        }
    }
}

/// A gamma per channel that brings each channel's mean to their common mean.
fn neutral_midtones(layer: &mut Layer) {
    let mut sum = [0f64; 3];
    let mut count = 0f64;
    for p in layer.pixels.chunks_exact(4).filter(|p| p[3] > 0) {
        (0..3).for_each(|c| sum[c] += f64::from(p[c]) / 255.0);
        count += 1.0;
    }
    if count == 0.0 {
        return;
    }
    let mean = sum.map(|v| v / count);
    let target = (mean[0] + mean[1] + mean[2]) / 3.0;
    let gamma = mean.map(|m| if m > 0.0 && m < 1.0 && target > 0.0 && target < 1.0 { target.ln() / m.ln() } else { 1.0 });
    each_rgb(layer, |_, c, v| ((f64::from(v) / 255.0).powf(gamma[c]) * 255.0) as f32);
}

/// The mean of `distance` samples along a line through each pixel.
fn motion(layer: &mut Layer, angle: f32, distance: i32) {
    let (w, h) = (layer.width as i32, layer.height as i32);
    let n = distance.clamp(1, 500);
    let (dy, dx) = angle.to_radians().sin_cos();
    let original = layer.pixels.clone();
    for (i, out) in layer.pixels.chunks_exact_mut(4).enumerate() {
        let (x, y) = (i as i32 % w, i as i32 / w);
        let (mut color, mut alpha) = ([0f32; 3], 0f32);
        for s in 0..n {
            let t = s as f32 - (n - 1) as f32 / 2.0;
            let sx = (x + (t * dx).round() as i32).clamp(0, w - 1);
            let sy = (y - (t * dy).round() as i32).clamp(0, h - 1);
            let p = &original[(sy * w + sx) as usize * 4..][..4];
            let a = f32::from(p[3]);
            (0..3).for_each(|c| color[c] += f32::from(p[c]) * a);
            alpha += a;
        }
        if alpha > 0.0 {
            (0..3).for_each(|c| out[c] = (color[c] / alpha).round() as u8);
        }
        out[3] = (alpha / n as f32).round() as u8;
    }
}

/// A blur in which a neighbor counts less the more it differs, per channel.
fn surface(layer: &mut Layer, r: i32, threshold: f32) {
    let (w, h) = (layer.width as i32, layer.height as i32);
    let original = layer.pixels.clone();
    each_rgb(layer, |i, c, v| {
        let (x, y) = (i as i32 % w, i as i32 / w);
        let (mut sum, mut total) = (0.0, 0.0);
        for sy in (y - r).max(0)..=(y + r).min(h - 1) {
            for sx in (x - r).max(0)..=(x + r).min(w - 1) {
                let p = &original[(sy * w + sx) as usize * 4..][..4];
                let n = f32::from(p[c]);
                let weight = (1.0 - (n - v).abs() / (2.5 * threshold)).max(0.0) * f32::from(p[3]);
                sum += n * weight;
                total += weight;
            }
        }
        if total > 0.0 { sum / total } else { v }
    });
}

/// Averages each pixel along an arc around the middle, or along the line to it.
fn radial(layer: &mut Layer, amount: f32, zoom: bool) {
    let (w, h) = (layer.width as i32, layer.height as i32);
    let middle = (w as f32 / 2.0, h as f32 / 2.0);
    let original = layer.pixels.clone();
    for (i, out) in layer.pixels.chunks_exact_mut(4).enumerate() {
        let (dx, dy) = ((i as i32 % w) as f32 + 0.5 - middle.0, (i as i32 / w) as f32 + 0.5 - middle.1);
        // At 100 the spin covers 50 degrees and the zoom half the distance.
        let length = dx.hypot(dy) * amount * if zoom { 0.005 } else { 0.5_f32.to_radians() };
        let n = (length.ceil() as i32 + 1).min(128);
        let (mut color, mut alpha) = ([0f32; 3], 0f32);
        for s in 0..n {
            let t = if n == 1 { 0.0 } else { s as f32 / (n - 1) as f32 - 0.5 };
            let (sx, sy) = if zoom {
                let k = 1.0 + t * amount * 0.005;
                (dx * k, dy * k)
            } else {
                let (sin, cos) = (t * amount * 0.5_f32.to_radians()).sin_cos();
                (dx * cos - dy * sin, dx * sin + dy * cos)
            };
            let x = ((middle.0 + sx).floor() as i32).clamp(0, w - 1);
            let y = ((middle.1 + sy).floor() as i32).clamp(0, h - 1);
            let p = &original[(y * w + x) as usize * 4..][..4];
            let a = f32::from(p[3]);
            (0..3).for_each(|c| color[c] += f32::from(p[c]) * a);
            alpha += a;
        }
        if alpha > 0.0 {
            (0..3).for_each(|c| out[c] = (color[c] / alpha).round() as u8);
        }
        out[3] = (alpha / n as f32).round() as u8;
    }
}

/// Blends the adjusted layer over itself. `strength` gets the pixel's index.
pub(crate) fn blend_adjusted(layer: &mut Layer, [exposure, contrast, temperature, saturation]: [i16; 4], strength: impl Fn(usize, &[u8]) -> f32) {
    let original = layer.pixels.clone();
    let mut changed = layer.clone();
    Filter::Vibrance(temperature, 0, 0, saturation).apply(&mut changed);
    Filter::Light(exposure, contrast, 0, 0, 0, 0).apply(&mut changed);
    each_rgb(layer, |i, c, v| v + (f32::from(changed.pixels[i * 4 + c]) - v) * strength(i, &original[i * 4..i * 4 + 3]));
}

/// A linear or radial gradient mask.
fn local(layer: &mut Layer, [shape, x0, y0, x1, y1, feather, invert, exposure, contrast, temperature, saturation]: [i16; 11]) {
    let w = layer.width as usize;
    let size = (layer.width as f32, layer.height as f32);
    let (ax, ay) = (f32::from(x0) / 100.0 * size.0, f32::from(y0) / 100.0 * size.1);
    let (bx, by) = (f32::from(x1) / 100.0 * size.0, f32::from(y1) / 100.0 * size.1);
    let soft = f32::from(feather) / 100.0;
    blend_adjusted(layer, [exposure, contrast, temperature, saturation], |i, _| {
        let (x, y) = ((i % w) as f32 + 0.5, (i / w) as f32 + 0.5);
        let strength = if shape == 0 {
            let (dx, dy) = (bx - ax, by - ay);
            1.0 - (((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0)
        } else {
            // An ellipse that fills the box between the two points.
            let (rx, ry) = ((bx - ax) / 2.0, (by - ay) / 2.0);
            let r = ((x - ax - rx) / rx).hypot((y - ay - ry) / ry);
            if r >= 1.0 { 0.0 } else { ((1.0 - r) / soft.max(f32::EPSILON)).min(1.0) }
        };
        if invert == 1 { 1.0 - strength } else { strength }
    });
}

/// A mask of the tones between two brightnesses, falling off over the feather.
fn range(layer: &mut Layer, [low, high, feather, invert, exposure, contrast, temperature, saturation]: [i16; 8]) {
    let soft = f32::from(feather);
    blend_adjusted(layer, [exposure, contrast, temperature, saturation], |_, p| {
        let tone = (f32::from(p[0]) * 299.0 + f32::from(p[1]) * 587.0 + f32::from(p[2]) * 114.0) / 2550.0;
        let outside = (f32::from(low) - tone).max(tone - f32::from(high)).max(0.0);
        let strength = if outside == 0.0 { 1.0 } else { (1.0 - outside / soft.max(f32::EPSILON)).max(0.0) };
        if invert == 1 { 1.0 - strength } else { strength }
    });
}

/// Full strength within half the range of the picked color, fading out at the range.
fn color_range(layer: &mut Layer, [red, green, blue, range, invert, exposure, contrast, temperature, saturation]: [i16; 9]) {
    let picked = [red, green, blue].map(f32::from);
    let range = f32::from(range).max(1.0);
    blend_adjusted(layer, [exposure, contrast, temperature, saturation], |_, p| {
        let far = (0..3).map(|c| (f32::from(p[c]) - picked[c]).abs()).fold(0.0, f32::max) / 2.55;
        let strength = (2.0 - 2.0 * far / range).clamp(0.0, 1.0);
        if invert == 1 { 1.0 - strength } else { strength }
    });
}

/// The inputs that the five curve points sit on.
pub const CURVE_INPUTS: [u8; 5] = [0, 64, 128, 192, 255];

/// A smooth curve through the five points (Catmull-Rom).
pub fn curve(points: [u8; 5]) -> [u8; 256] {
    let x = CURVE_INPUTS.map(f32::from);
    let y = points.map(f32::from);
    let slope = |i: usize| {
        let (a, b) = (i.saturating_sub(1), (i + 1).min(4));
        (y[b] - y[a]) / (x[b] - x[a])
    };
    std::array::from_fn(|v| {
        let v = v as f32;
        let i = (0..4).rfind(|&i| x[i] <= v).unwrap_or(0);
        let h = x[i + 1] - x[i];
        let t = (v - x[i]) / h;
        let (t2, t3) = (t * t, t * t * t);
        let value = (2.0 * t3 - 3.0 * t2 + 1.0) * y[i] + (t3 - 2.0 * t2 + t) * h * slope(i) + (-2.0 * t3 + 3.0 * t2) * y[i + 1] + (t3 - t2) * h * slope(i + 1);
        value.round().clamp(0.0, 255.0) as u8
    })
}

/// The pixels after each colour channel takes the darkest value within `r`.
fn minimum(layer: &Layer, r: isize, round: bool) -> Vec<u8> {
    let (w, h) = (layer.width as isize, layer.height as isize);
    let reach: Vec<(isize, isize)> = (-r..=r).flat_map(|dy| (-r..=r).map(move |dx| (dx, dy))).filter(|(dx, dy)| !round || dx * dx + dy * dy <= r * r).collect();
    let mut out = layer.pixels.clone();
    for (i, px) in out.chunks_exact_mut(4).enumerate() {
        let (x, y) = (i as isize % w, i as isize / w);
        for (dx, dy) in &reach {
            let (xx, yy) = (x + dx, y + dy);
            if xx >= 0 && yy >= 0 && xx < w && yy < h {
                let j = (yy * w + xx) as usize * 4;
                for c in 0..3 {
                    px[c] = px[c].min(layer.pixels[j + c]);
                }
            }
        }
    }
    out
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Turn {
    Clockwise,
    CounterClockwise,
    Half,
}

/// Turns `layer` with its canvas of size `(cw, ch)`.
pub fn rotate_layer(layer: &mut Layer, turn: Turn, (cw, ch): (u32, u32)) {
    if let Some(mask) = &mut layer.mask {
        // Rotate the mask by way of a picture the same size.
        let mut picture = Layer::new_transparent(String::new(), String::new(), mask.width, mask.height);
        (picture.x, picture.y) = (mask.x, mask.y);
        for (px, &v) in picture.pixels.as_chunks_mut::<4>().0.iter_mut().zip(&mask.data) {
            *px = [v; 4];
        }
        rotate_layer(&mut picture, turn, (cw, ch));
        (mask.x, mask.y, mask.width, mask.height) = (picture.x, picture.y, picture.width, picture.height);
        mask.data = picture.pixels.iter().step_by(4).copied().collect();
    }
    if layer.is_empty_kind() {
        return;
    }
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
    layer.transform_text(match turn {
        Turn::Clockwise => [0.0, 1.0, -1.0, 0.0, ch as f32, 0.0],
        Turn::CounterClockwise => [0.0, -1.0, 1.0, 0.0, 0.0, cw as f32],
        Turn::Half => [-1.0, 0.0, 0.0, -1.0, cw as f32, ch as f32],
    });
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
    fn tone_adjustments_give_exact_values() {
        let run = |f: Filter, px: [u8; 4]| {
            let mut l = layer(1, 1, &[px]);
            f.apply(&mut l);
            l.pixels
        };
        assert_eq!(curve(CURVE_INPUTS), std::array::from_fn(|i| i as u8));
        assert_eq!(run(Filter::Levels(50, 100, 150), [100, 20, 200, 9]), [128, 0, 255, 9]);
        assert_eq!(run(Filter::LevelsOut(50, 100, 150, 10, 210), [50, 20, 200, 9]), [10, 10, 210, 9]);
        assert_eq!(run(Filter::Curves([255, 192, 128, 64, 0]), [0, 128, 255, 9]), [255, 128, 0, 9]);
        assert_eq!(run(Filter::HueSaturation(120, 0, 0), [255, 0, 0, 9]), [0, 255, 0, 9]);
        assert_eq!(run(Filter::HueSaturation(0, -100, 0), [255, 0, 0, 9]), [128, 128, 128, 9]);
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
