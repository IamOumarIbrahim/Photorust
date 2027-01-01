//! A layer mask: how much of each canvas pixel of a layer shows, 0 to 255.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Mask {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    /// Row by row. Saved beside the manifest as a gray picture.
    #[serde(skip)]
    pub data: Vec<u8>,
    /// Coverage outside the buffer.
    pub outside: u8,
    pub disabled: bool,
    /// Percent; below 100 the hidden parts show through.
    #[serde(default = "full")]
    pub density: u8,
    /// Blur radius of the edges in pixels.
    #[serde(default)]
    feather: f32,
    /// The blurred copy of `data`, made when first needed.
    #[serde(skip)]
    soft: std::sync::OnceLock<Vec<u8>>,
}

fn full() -> u8 {
    100
}

impl Mask {
    pub fn filled(width: u32, height: u32, value: u8) -> Self {
        Self { x: 0, y: 0, width, height, data: vec![value; width as usize * height as usize], outside: value, disabled: false, density: 100, feather: 0.0, soft: Default::default() }
    }

    /// Replaces the painted values; the size stays the same.
    pub fn set_data(&mut self, data: Vec<u8>) {
        if data.len() == self.data.len() {
            self.data = data;
            self.soft = Default::default();
        }
    }

    fn index(&self, cx: i32, cy: i32) -> Option<usize> {
        let (x, y) = (cx - self.x, cy - self.y);
        (x >= 0 && y >= 0 && (x as u32) < self.width && (y as u32) < self.height)
            .then(|| y as usize * self.width as usize + x as usize)
    }

    /// The mask as painted.
    pub fn value(&self, cx: i32, cy: i32) -> u8 {
        self.index(cx, cy).map_or(self.outside, |i| self.data[i])
    }

    /// How much shows, with feather and density applied.
    pub fn coverage(&self, cx: i32, cy: i32) -> u8 {
        let value = self.index(cx, cy).map_or(self.outside, |i| if self.feather > 0.0 { self.soft()[i] } else { self.data[i] });
        255 - (u32::from(255 - value) * u32::from(self.density) / 100) as u8
    }

    fn soft(&self) -> &[u8] {
        self.soft.get_or_init(|| {
            image::GrayImage::from_raw(self.width, self.height, self.data.clone())
                .map_or_else(|| self.data.clone(), |picture| image::imageops::blur(&picture, self.feather).into_raw())
        })
    }

    pub fn feather(&self) -> f32 {
        self.feather
    }

    pub fn set_feather(&mut self, radius: f32) {
        self.feather = radius.max(0.0);
        self.soft.take();
    }

    /// Writes one canvas pixel; pixels outside the buffer are left alone.
    pub fn set(&mut self, cx: i32, cy: i32, value: u8) {
        if let Some(i) = self.index(cx, cy) {
            self.data[i] = value;
            self.soft.take();
        }
    }

    pub fn invert(&mut self) {
        self.data.iter_mut().for_each(|v| *v = 255 - *v);
        self.outside = 255 - self.outside;
        self.soft.take();
    }

    pub fn resample(&mut self, kx: f32, ky: f32) {
        let w = ((self.width as f32 * kx).round() as u32).max(1);
        let h = ((self.height as f32 * ky).round() as u32).max(1);
        let Some(source) = image::GrayImage::from_raw(self.width, self.height, std::mem::take(&mut self.data)) else {
            return;
        };
        self.data = image::imageops::resize(&source, w, h, image::imageops::FilterType::Triangle).into_raw();
        (self.width, self.height) = (w, h);
        self.soft.take();
        (self.x, self.y) = ((self.x as f32 * kx).round() as i32, (self.y as f32 * ky).round() as i32);
    }
}
