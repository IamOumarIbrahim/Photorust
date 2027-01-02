//! PDF export, PDF Presentation, the Image Processor and slices.
use std::io::Write;
use std::path::{Path, PathBuf};

use image::{DynamicImage, RgbImage, RgbaImage, imageops::FilterType};

use crate::engine::RustEngine;
use crate::error::{PhotoRustError, Result};

fn fail(message: impl Into<String>) -> PhotoRustError {
    PhotoRustError::Io(std::io::Error::other(message.into()))
}

/// Neither JPEG nor these PDFs keep transparency: it turns white.
fn on_white(image: &RgbaImage) -> RgbImage {
    RgbImage::from_fn(image.width(), image.height(), |x, y| {
        let [r, g, b, a] = image.get_pixel(x, y).0;
        let over = |c: u8| ((u32::from(c) * u32::from(a) + 255 * (255 - u32::from(a)) + 127) / 255) as u8;
        image::Rgb([over(r), over(g), over(b)])
    })
}

/// The picture files in a folder, by name.
fn pictures(folder: &Path) -> Result<Vec<PathBuf>> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(folder)?.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| {
        let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
        p.is_file() && ["png", "jpg", "jpeg", "webp", "tif", "tiff", "bmp", "gif"].contains(&ext.as_str())
    }).collect();
    found.sort();
    Ok(found)
}

/// One page for each picture, sized for `resolution` pixels per inch.
fn write_pdf(path: &Path, pages: impl ExactSizeIterator<Item = Result<RgbImage>>, resolution: f32) -> Result<()> {
    let count = pages.len();
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    let mut object = |out: &mut Vec<u8>, body: &str, stream: Option<&[u8]>| -> Result<()> {
        offsets.push(out.len());
        write!(out, "{} 0 obj\n{body}\n", offsets.len())?;
        if let Some(data) = stream {
            out.extend_from_slice(b"stream\n");
            out.extend_from_slice(data);
            out.extend_from_slice(b"\nendstream\n");
        }
        out.extend_from_slice(b"endobj\n");
        Ok(())
    };
    let kids: String = (0..count).map(|i| format!("{} 0 R ", 3 + i * 3)).collect();
    object(&mut out, "<< /Type /Catalog /Pages 2 0 R >>", None)?;
    object(&mut out, &format!("<< /Type /Pages /Kids [ {kids}] /Count {count} >>"), None)?;
    for (i, page) in pages.enumerate() {
        let picture = page?;
        let (w, h) = picture.dimensions();
        let (pw, ph) = (w as f32 * 72.0 / resolution, h as f32 * 72.0 / resolution);
        let mut jpeg = Vec::new();
        picture.write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 92))?;
        let first = 3 + i * 3;
        object(&mut out, &format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {pw:.2} {ph:.2}] /Contents {} 0 R /Resources << /XObject << /P {} 0 R >> >> >>", first + 1, first + 2), None)?;
        let draw = format!("q {pw:.2} 0 0 {ph:.2} 0 0 cm /P Do Q");
        object(&mut out, &format!("<< /Length {} >>", draw.len()), Some(draw.as_bytes()))?;
        object(&mut out, &format!("<< /Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>", jpeg.len()), Some(&jpeg))?;
    }
    let table = out.len();
    write!(out, "xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1)?;
    for offset in &offsets {
        writeln!(out, "{offset:010} 00000 n ")?;
    }
    write!(out, "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{table}\n%%EOF\n", offsets.len() + 1)?;
    std::fs::write(path, out)?;
    Ok(())
}

impl RustEngine {
    fn flattened(&mut self) -> Result<(RgbaImage, f32, String, String)> {
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        let (w, h) = (active.meta.width, active.meta.height);
        let image = RgbaImage::from_raw(w, h, active.composite().to_vec()).ok_or(PhotoRustError::InvalidCanvasSize { width: w, height: h })?;
        Ok((image, active.meta.resolution.max(1.0), active.meta.id.clone(), active.meta.name.clone()))
    }

    pub fn export_pdf(&mut self, path: &Path) -> Result<()> {
        let (image, resolution, ..) = self.flattened()?;
        write_pdf(path, [Ok(on_white(&image))].into_iter(), resolution)
    }

    /// A PDF with a page for every picture in `folder`, at 72 pixels per inch.
    pub fn pdf_presentation(&self, folder: &Path, path: &Path) -> Result<()> {
        let found = pictures(folder)?;
        if found.is_empty() {
            return Err(fail("There are no pictures in that folder"));
        }
        write_pdf(path, found.iter().map(|p| Ok(on_white(&image::open(p)?.to_rgba8()))), 72.0)
    }

    /// Saves every picture in `from` into `to` as `format`, no side longer than
    /// `max_side`. Files already there are left alone. Returns (written, skipped).
    pub fn process_images(&self, from: &Path, to: &Path, format: &str, max_side: Option<u32>) -> Result<(usize, usize)> {
        if !["jpg", "png", "webp", "tif"].contains(&format) {
            return Err(fail("The format must be jpg, png, webp or tif"));
        }
        let found = pictures(from)?;
        std::fs::create_dir_all(to)?;
        let (mut written, mut skipped) = (0, 0);
        for path in found {
            let target = to.join(path.file_stem().unwrap_or_default()).with_added_extension(format);
            let Ok(mut picture) = image::open(&path) else {
                skipped += 1;
                continue;
            };
            if target.exists() {
                skipped += 1;
                continue;
            }
            if let Some(side) = max_side.filter(|&s| s > 0 && s < picture.width().max(picture.height())) {
                picture = picture.resize(side, side, FilterType::Lanczos3);
            }
            if format == "jpg" {
                picture = DynamicImage::ImageRgb8(on_white(&picture.to_rgba8()));
            } else {
                picture = DynamicImage::ImageRgba8(picture.to_rgba8());
            }
            picture.save(&target)?;
            written += 1;
        }
        Ok((written, skipped))
    }

    /// Slices of the active document, as left, top, right, bottom.
    pub fn slices(&self) -> &[[i32; 4]] {
        self.active.as_ref().and_then(|a| self.slices.get(&a.meta.id)).map_or(&[], Vec::as_slice)
    }

    pub fn add_slice(&mut self, [x0, y0, x1, y1]: [i32; 4]) -> Result<()> {
        let active = self.active.as_ref().ok_or(PhotoRustError::NoActiveProject)?;
        let area = [x0.max(0), y0.max(0), x1.min(active.meta.width as i32), y1.min(active.meta.height as i32)];
        if area[2] <= area[0] || area[3] <= area[1] {
            return Err(fail("The slice is outside the canvas or empty"));
        }
        self.slices.entry(active.meta.id.clone()).or_default().push(area);
        Ok(())
    }

    pub fn clear_slices(&mut self) {
        if let Some(a) = &self.active {
            self.slices.remove(&a.meta.id);
        }
    }

    /// One PNG for each slice. Refuses to replace a file.
    pub fn export_slices(&mut self, to: &Path) -> Result<usize> {
        let (image, _, _, name) = self.flattened()?;
        let areas = self.slices().to_vec();
        if areas.is_empty() {
            return Err(fail("There are no slices; draw some with the Slice tool"));
        }
        let name = name.replace(['/', '\\', ' '], "_");
        let targets: Vec<PathBuf> = (1..=areas.len()).map(|i| to.join(format!("{name}_{i:02}.png"))).collect();
        if let Some(taken) = targets.iter().find(|t| t.exists()) {
            return Err(fail(format!("{} already exists", taken.display())));
        }
        std::fs::create_dir_all(to)?;
        for ([x0, y0, x1, y1], target) in areas.iter().zip(&targets) {
            // The canvas may have shrunk since the slice was drawn.
            let (x, y) = ((*x0 as u32).min(image.width() - 1), (*y0 as u32).min(image.height() - 1));
            let (w, h) = (((x1 - x0) as u32).min(image.width() - x), ((y1 - y0) as u32).min(image.height() - y));
            image::imageops::crop_imm(&image, x, y, w, h).to_image().save(target)?;
        }
        Ok(areas.len())
    }
}
