//! Timelapse: one frame per edit, exported as an MP4 by ffmpeg.
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use image::{RgbImage, RgbaImage, codecs::jpeg::JpegEncoder};

pub const MAX_SIDE: u32 = 2560;
const MAX_FRAMES: usize = 3000;
/// Edits shown per second at 1x.
const RATE: f32 = 5.0;

#[derive(Debug, Clone, Default)]
pub struct Timelapse {
    frames: Vec<Vec<u8>>,
    last: u64,
    /// Size of the newest frame, which sets the size of the video.
    size: (u32, u32),
    pub recording: bool,
}

impl Timelapse {
    pub fn len(&self) -> usize {
        self.frames.len()
    }

    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    /// Adds the picture unless it is the same as the last frame. Recording stops when full.
    pub fn capture(&mut self, width: u32, height: u32, rgba: &[u8]) {
        let mut hasher = DefaultHasher::new();
        (width, height, rgba).hash(&mut hasher);
        let hash = hasher.finish();
        if !self.frames.is_empty() && hash == self.last {
            return;
        }
        let Some(mut picture) = RgbaImage::from_raw(width, height, rgba.to_vec()) else { return };
        let long = width.max(height);
        if long > MAX_SIDE {
            let side = |v: u32| (u64::from(v) * u64::from(MAX_SIDE) / u64::from(long)).max(1) as u32;
            picture = image::imageops::thumbnail(&picture, side(width), side(height));
        }
        // A video has no transparency: the picture is laid over white.
        let flat = RgbImage::from_fn(picture.width(), picture.height(), |x, y| {
            let [r, g, b, a] = picture.get_pixel(x, y).0.map(u32::from);
            image::Rgb([r, g, b].map(|c| ((c * a + 255 * (255 - a) + 127) / 255) as u8))
        });
        let mut jpeg = Vec::new();
        if flat.write_with_encoder(JpegEncoder::new_with_quality(&mut jpeg, 92)).is_ok() {
            self.frames.push(jpeg);
            (self.last, self.size) = (hash, flat.dimensions());
        }
        if self.frames.len() >= MAX_FRAMES {
            self.recording = false;
        }
    }

    /// Writes the video; the last frame is held for a second.
    pub fn export(&self, path: &Path, speed: f32) -> Result<(), String> {
        if !(0.25..=8.0).contains(&speed) {
            return Err("Speed must be 0.25 to 8".to_string());
        }
        if !path.extension().is_some_and(|x| x.eq_ignore_ascii_case("mp4")) {
            return Err("A timelapse is saved as .mp4".to_string());
        }
        let Some(last) = self.frames.last() else { return Err("The timelapse has no frames".to_string()) };
        let rate = RATE * speed;
        // The encoder needs even sides.
        let (w, h) = (self.size.0.max(2) & !1, self.size.1.max(2) & !1);
        let fit = format!("scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2,format=yuv420p");
        let mut child = Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-f", "image2pipe", "-c:v", "mjpeg", "-framerate", &rate.to_string(), "-i", "-"])
            .args(["-vf", &fit, "-c:v", "libx264", "-crf", "18"])
            .arg(path)
            .stdin(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("ffmpeg is needed to export a timelapse: {e}"))?;
        let mut sent = Ok(());
        if let Some(mut pipe) = child.stdin.take() {
            let held = std::iter::repeat_n(last, rate.round().max(1.0) as usize);
            sent = self.frames.iter().chain(held).try_for_each(|f| pipe.write_all(f));
        }
        let done = child.wait_with_output().map_err(|e| e.to_string())?;
        if !done.status.success() || sent.is_err() {
            return Err(format!("ffmpeg failed: {}", String::from_utf8_lossy(&done.stderr).trim()));
        }
        Ok(())
    }
}
