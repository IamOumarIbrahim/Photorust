//! Gradients with colour and opacity stops.
use eframe::egui::{Pos2, Vec2};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GradientStyle {
    #[default]
    Linear,
    Radial,
    Angle,
    Reflected,
    Diamond,
}

impl GradientStyle {
    pub const ALL: [(Self, &'static str); 5] =
        [(Self::Linear, "Linear"), (Self::Radial, "Radial"), (Self::Angle, "Angle"), (Self::Reflected, "Reflected"), (Self::Diamond, "Diamond")];

    /// How far `p` is from the first color (0) to the second (1) for a drag from `from` to `to`.
    pub fn position(self, from: Pos2, to: Pos2, p: Pos2) -> f32 {
        let (along, d) = (to - from, p - from);
        let length = along.length_sq();
        let across = Vec2::new(-along.y, along.x);
        match self {
            Self::Linear => d.dot(along) / length,
            Self::Reflected => (d.dot(along) / length).abs(),
            Self::Radial => (d.length_sq() / length).sqrt(),
            Self::Diamond => (d.dot(along).abs() + d.dot(across).abs()) / length,
            Self::Angle => (d.dot(across).atan2(d.dot(along)) / std::f32::consts::TAU).rem_euclid(1.0),
        }
        .clamp(0.0, 1.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Stop {
    /// Place along the gradient, 0 to 1.
    pub at: f32,
    pub color: [u8; 3],
    #[serde(default = "opaque")]
    pub opacity: f32,
}

fn opaque() -> f32 {
    1.0
}

/// A gradient fill with up to eight stops; `count` of them are in use.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Ramp {
    /// Place, red, green, blue and opacity; place and opacity in percent.
    pub stops: [[u8; 5]; 8],
    pub count: u8,
    pub style: GradientStyle,
    pub angle: i16,
    pub scale: u16,
    pub reverse: bool,
    pub dither: bool,
}

impl Ramp {
    pub fn two(from: [u8; 3], to: [u8; 3]) -> Self {
        let mut stops = [[0; 5]; 8];
        stops[0] = [0, from[0], from[1], from[2], 100];
        stops[1] = [100, to[0], to[1], to[2], 100];
        Self { stops, count: 2, style: GradientStyle::Linear, angle: 90, scale: 100, reverse: false, dither: false }
    }

    pub fn is_valid(&self) -> bool {
        (2..=8).contains(&self.count)
            && self.stops[..usize::from(self.count)].iter().all(|s| s[0] <= 100 && s[4] <= 100)
            && (-180..=180).contains(&self.angle)
            && (10..=150).contains(&self.scale)
    }

    pub fn gradient(&self) -> Gradient {
        let stops = self.stops[..usize::from(self.count.min(8))]
            .iter()
            .map(|&[at, r, g, b, opacity]| Stop { at: f32::from(at) / 100.0, color: [r, g, b], opacity: f32::from(opacity) / 100.0 })
            .collect();
        Gradient { stops, smoothness: 0.0 }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Gradient {
    pub stops: Vec<Stop>,
    /// 0 blends in straight lines, 1 eases in and out of each stop.
    pub smoothness: f32,
}

impl Gradient {
    pub fn two(from: [u8; 3], to: [u8; 3]) -> Self {
        let stop = |at, color| Stop { at, color, opacity: 1.0 };
        Self { stops: vec![stop(0.0, from), stop(1.0, to)], smoothness: 0.0 }
    }

    /// A random gradient; roughness 0 to 1 sets how many colours it has.
    pub fn noise(seed: u32, roughness: f32, restrict: bool, transparency: bool) -> Self {
        let count = 3 + (roughness.clamp(0.0, 1.0) * 29.0) as u32;
        let mut state = seed.max(1);
        let mut random = || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            (state >> 24) as u8
        };
        // Restricted colours stay away from the fully saturated extremes.
        let keep = |v: u8| if restrict { 32 + (u16::from(v) * 3 / 4) as u8 } else { v };
        let stops = (0..count)
            .map(|i| Stop {
                at: i as f32 / (count - 1) as f32,
                color: [keep(random()), keep(random()), keep(random())],
                opacity: if transparency { f32::from(random()) / 255.0 } else { 1.0 },
            })
            .collect();
        Self { stops, smoothness: 0.0 }
    }

    pub fn presets(fg: [u8; 3], bg: [u8; 3]) -> Vec<(&'static str, Self)> {
        let mut clear = Self::two(fg, fg);
        clear.stops[1].opacity = 0.0;
        vec![
            ("Foreground to Background", Self::two(fg, bg)),
            ("Foreground to Transparent", clear),
            ("Black, White", Self::two([0; 3], [255; 3])),
            ("Blue to Orange", Self::two([20, 60, 160], [255, 150, 40])),
        ]
    }

    /// Colour and opacity (0 to 255 each) at `t`. Stops may be in any order.
    pub fn sample(&self, t: f32) -> [f32; 4] {
        let value = |s: &Stop| {
            let [r, g, b] = s.color.map(f32::from);
            [r, g, b, s.opacity.clamp(0.0, 1.0) * 255.0]
        };
        let below = self.stops.iter().filter(|s| s.at <= t).max_by(|a, b| a.at.total_cmp(&b.at));
        let above = self.stops.iter().filter(|s| s.at > t).min_by(|a, b| a.at.total_cmp(&b.at));
        match (below, above) {
            (Some(a), Some(b)) => {
                let k = (t - a.at) / (b.at - a.at);
                let k = k + (k * k * (3.0 - 2.0 * k) - k) * self.smoothness;
                let (a, b) = (value(a), value(b));
                std::array::from_fn(|c| a[c] + (b[c] - a[c]) * k)
            }
            (Some(s), None) | (None, Some(s)) => value(s),
            (None, None) => [0.0; 4],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_blends_colour_and_opacity_between_stops() {
        let mut g = Gradient::two([0; 3], [200, 100, 0]);
        g.stops[1].opacity = 0.0;
        assert_eq!(g.sample(0.25), [50.0, 25.0, 0.0, 191.25]);
        assert_eq!(g.sample(-1.0), [0.0, 0.0, 0.0, 255.0]);
        assert_eq!(g.sample(2.0), [200.0, 100.0, 0.0, 0.0]);
        g.smoothness = 1.0;
        assert_eq!(g.sample(0.25)[0], 31.25);
    }
}
