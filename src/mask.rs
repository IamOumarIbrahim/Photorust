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
}

impl Mask {
    pub fn filled(width: u32, height: u32, value: u8) -> Self {
        Self { x: 0, y: 0, width, height, data: vec![value; width as usize * height as usize], outside: value, disabled: false }
    }

    fn index(&self, cx: i32, cy: i32) -> Option<usize> {
        let (x, y) = (cx - self.x, cy - self.y);
        (x >= 0 && y >= 0 && (x as u32) < self.width && (y as u32) < self.height)
            .then(|| y as usize * self.width as usize + x as usize)
    }

    pub fn coverage(&self, cx: i32, cy: i32) -> u8 {
        self.index(cx, cy).map_or(self.outside, |i| self.data[i])
    }

    /// Writes one canvas pixel; pixels outside the buffer are left alone.
    pub fn set(&mut self, cx: i32, cy: i32, value: u8) {
        if let Some(i) = self.index(cx, cy) {
            self.data[i] = value;
        }
    }

    pub fn invert(&mut self) {
        self.data.iter_mut().for_each(|v| *v = 255 - *v);
        self.outside = 255 - self.outside;
    }

    pub fn resample(&mut self, kx: f32, ky: f32) {
        let w = ((self.width as f32 * kx).round() as u32).max(1);
        let h = ((self.height as f32 * ky).round() as u32).max(1);
        let Some(source) = image::GrayImage::from_raw(self.width, self.height, std::mem::take(&mut self.data)) else {
            return;
        };
        self.data = image::imageops::resize(&source, w, h, image::imageops::FilterType::Triangle).into_raw();
        (self.width, self.height) = (w, h);
        (self.x, self.y) = ((self.x as f32 * kx).round() as i32, (self.y as f32 * ky).round() as i32);
    }
}
