//! A painted Camera Raw mask: brush strokes that choose where to adjust.
use crate::canvas::Layer;

/// Points and the brush's width are percentages, so that a mask painted on a
/// small preview fits the full layer. The width is of the longer side.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Stroke {
    pub points: Vec<(f32, f32)>,
    pub size: f32,
    pub erase: bool,
}

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BrushMask {
    pub strokes: Vec<Stroke>,
    pub exposure: i16,
    pub contrast: i16,
    pub temperature: i16,
    pub saturation: i16,
}

impl BrushMask {
    pub fn is_valid(&self) -> bool {
        let percent = |v: f32| (0.0..=100.0).contains(&v);
        !self.strokes.is_empty()
            && self.strokes.iter().all(|s| !s.points.is_empty() && s.size > 0.0 && percent(s.size) && s.points.iter().all(|p| percent(p.0) && percent(p.1)))
            && (-500..=500).contains(&self.exposure)
            && [self.contrast, self.temperature, self.saturation].iter().all(|v| (-100..=100).contains(v))
    }

    /// Whether applying it would change anything.
    pub fn changes(&self) -> bool {
        !self.strokes.is_empty() && [self.exposure, self.contrast, self.temperature, self.saturation] != [0; 4]
    }

    /// How strongly each pixel is covered, from 0 to 1. The outer half of the brush is soft.
    fn coverage(&self, width: usize, height: usize) -> Vec<f32> {
        let mut out = vec![0.0_f32; width * height];
        let mut one = vec![0.0_f32; width * height];
        for stroke in &self.strokes {
            one.fill(0.0);
            let radius = (stroke.size / 100.0 * width.max(height) as f32 / 2.0).max(0.5);
            let at = |p: (f32, f32)| (p.0 / 100.0 * width as f32, p.1 / 100.0 * height as f32);
            for i in 0..stroke.points.len() {
                let (a, b) = (at(stroke.points[i.saturating_sub(1)]), at(stroke.points[i]));
                let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                let span = |low: f32, high: f32, limit: usize| (low - radius).max(0.0) as usize..((high + radius).ceil() as usize).min(limit);
                for y in span(a.1.min(b.1), a.1.max(b.1), height) {
                    for x in span(a.0.min(b.0), a.0.max(b.0), width) {
                        let (px, py) = (x as f32 + 0.5 - a.0, y as f32 + 0.5 - a.1);
                        let t = ((px * dx + py * dy) / (dx * dx + dy * dy).max(f32::EPSILON)).clamp(0.0, 1.0);
                        let strength = ((1.0 - (px - t * dx).hypot(py - t * dy) / radius) * 2.0).clamp(0.0, 1.0);
                        let cell = &mut one[y * width + x];
                        *cell = cell.max(strength);
                    }
                }
            }
            // A whole stroke is laid at once, so that its joints do not build up.
            for (total, &new) in out.iter_mut().zip(&one) {
                *total = if stroke.erase { *total * (1.0 - new) } else { total.max(new) };
            }
        }
        out
    }

    pub fn apply(&self, layer: &mut Layer) {
        let covered = self.coverage(layer.width as usize, layer.height as usize);
        crate::filters::blend_adjusted(layer, [self.exposure, self.contrast, self.temperature, self.saturation], |i, _| covered[i]);
    }
}
