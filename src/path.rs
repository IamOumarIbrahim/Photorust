//! Pen paths: anchors joined by Bezier curves.
use serde::{Deserialize, Serialize};

pub const MAX_ANCHORS: usize = 1000;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Anchor {
    /// Canvas position.
    pub point: [f32; 2],
    /// Curve handle on the side of the previous anchor; none gives a straight side.
    #[serde(default, rename = "in")]
    pub handle_in: Option<[f32; 2]>,
    /// Curve handle on the side of the next anchor.
    #[serde(default, rename = "out")]
    pub handle_out: Option<[f32; 2]>,
}

impl Anchor {
    pub fn corner(point: [f32; 2]) -> Self {
        Self { point, handle_in: None, handle_out: None }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct VectorPath {
    pub anchors: Vec<Anchor>,
    pub closed: bool,
}

impl VectorPath {
    /// The path as straight pieces; a closed path ends where it starts.
    pub fn flatten(&self) -> Vec<(f32, f32)> {
        const STEPS: usize = 24;
        let Some(first) = self.anchors.first() else { return Vec::new() };
        let mut out = vec![(first.point[0], first.point[1])];
        let count = self.anchors.len();
        for i in 0..if self.closed { count } else { count - 1 } {
            let (a, b) = (self.anchors[i], self.anchors[(i + 1) % count]);
            let (p1, p2) = (a.handle_out.unwrap_or(a.point), b.handle_in.unwrap_or(b.point));
            for k in 1..=STEPS {
                let t = k as f32 / STEPS as f32;
                let s = 1.0 - t;
                let at = |k: usize| s * s * s * a.point[k] + 3.0 * s * s * t * p1[k] + 3.0 * s * t * t * p2[k] + t * t * t * b.point[k];
                out.push((at(0), at(1)));
            }
        }
        out
    }
}
