//! PSD open and save: 8-bit RGB layers with position, opacity, visibility, blend mode,
//! name, layer mask and groups. Type, effects and adjustments are not carried over.
use crate::canvas::Layer;
use crate::error::{PhotoRustError, Result};
use crate::mask::Mask;
use crate::style::BlendMode;

const KEYS: [(BlendMode, &[u8; 4]); 27] = {
    use BlendMode::*;
    [
        (Normal, b"norm"), (Dissolve, b"diss"), (DarkerColor, b"dkCl"), (LighterColor, b"lgCl"), (VividLight, b"vLit"),
        (LinearLight, b"lLit"), (PinLight, b"pLit"), (HardMix, b"hMix"), (Darken, b"dark"), (Multiply, b"mul "), (ColorBurn, b"idiv"), (LinearBurn, b"lbrn"),
        (Lighten, b"lite"), (Screen, b"scrn"), (ColorDodge, b"div "), (LinearDodge, b"lddg"), (Overlay, b"over"),
        (SoftLight, b"sLit"), (HardLight, b"hLit"), (Difference, b"diff"), (Exclusion, b"smud"), (Subtract, b"fsub"),
        (Divide, b"fdiv"), (Hue, b"hue "), (Saturation, b"sat "), (Color, b"colr"), (Luminosity, b"lum "),
    ]
};

fn bad(what: &str) -> PhotoRustError {
    std::io::Error::new(std::io::ErrorKind::InvalidData, format!("PSD: {what}")).into()
}

struct Reader<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.at.checked_add(n).filter(|&e| e <= self.data.len()).ok_or_else(|| bad("file is cut short"))?;
        let out = &self.data[self.at..end];
        self.at = end;
        Ok(out)
    }
    fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16> {
        let b = self.take(2)?;
        Ok(u16::from_be_bytes([b[0], b[1]]))
    }
    fn u32(&mut self) -> Result<u32> {
        let b = self.take(4)?;
        Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn i32(&mut self) -> Result<i32> {
        Ok(self.u32()? as i32)
    }
    /// A length followed by that many bytes.
    fn block(&mut self) -> Result<Reader<'a>> {
        let n = self.u32()? as usize;
        Ok(Reader { data: self.take(n)?, at: 0 })
    }
    fn left(&self) -> usize {
        self.data.len() - self.at
    }

    /// `channels` planes of `w` x `h` bytes that share one compression code.
    fn planes(&mut self, w: usize, h: usize, channels: usize) -> Result<Vec<u8>> {
        let size = w.checked_mul(h).and_then(|n| n.checked_mul(channels)).filter(|&n| n <= 1 << 30);
        let size = size.ok_or_else(|| bad("picture is too large"))?;
        match self.u16()? {
            0 => Ok(self.take(size)?.to_vec()),
            1 => {
                let mut lengths = Vec::new();
                for _ in 0..h * channels {
                    lengths.push(self.u16()? as usize);
                }
                let mut out = Vec::new();
                for n in lengths {
                    let mut row = Reader { data: self.take(n)?, at: 0 };
                    let end = out.len() + w;
                    while row.left() > 0 && out.len() < end {
                        let code = row.u8()? as i8;
                        if code >= 0 {
                            out.extend_from_slice(row.take(code as usize + 1)?);
                        } else if code != -128 {
                            let byte = row.u8()?;
                            out.resize(out.len() + (1 - i32::from(code)) as usize, byte);
                        }
                    }
                    out.resize(end, 0);
                }
                Ok(out)
            }
            _ => Err(bad("ZIP-compressed layers are not supported")),
        }
    }
}

struct Record {
    rect: [i32; 4],
    channels: Vec<(i16, usize)>,
    mask: Option<([i32; 4], u8, u8)>,
    layer: Layer,
    section: u32,
}

fn extent([top, left, bottom, right]: [i32; 4]) -> (usize, usize) {
    ((i64::from(right) - i64::from(left)).clamp(0, 30_000) as usize, (i64::from(bottom) - i64::from(top)).clamp(0, 30_000) as usize)
}

fn record(r: &mut Reader) -> Result<Record> {
    let rect = [r.i32()?, r.i32()?, r.i32()?, r.i32()?];
    let mut channels = Vec::new();
    for _ in 0..r.u16()? {
        channels.push((r.u16()? as i16, r.u32()? as usize));
    }
    r.take(4)?;
    let key = r.take(4)?;
    let (opacity, clipping, flags, _) = (r.u8()?, r.u8()?, r.u8()?, r.u8()?);
    let mut extra = r.block()?;

    let mut layer = Layer::new_transparent(String::new(), String::new(), 0, 0);
    layer.opacity = f32::from(opacity) / 255.0;
    layer.visible = flags & 2 == 0;
    layer.clipped = clipping != 0;
    let blend = |key: &[u8]| KEYS.iter().find(|(_, k)| k.as_slice() == key).map(|(m, _)| *m);
    layer.style.blend = blend(key).unwrap_or_default();

    let mut m = extra.block()?;
    let mask = if m.left() >= 18 {
        Some(([m.i32()?, m.i32()?, m.i32()?, m.i32()?], m.u8()?, m.u8()?))
    } else {
        None
    };
    extra.block()?; // blending ranges
    let n = extra.u8()? as usize;
    layer.name = String::from_utf8_lossy(extra.take(n)?).into_owned();
    extra.take((4 - (n + 1) % 4) % 4)?;

    let mut section = 0;
    while extra.left() >= 12 {
        extra.take(4)?;
        let tag = extra.take(4)?;
        let mut body = extra.block()?;
        if tag == b"luni" {
            let count = body.u32()? as usize;
            let mut units = Vec::new();
            for _ in 0..count {
                units.push(body.u16()?);
            }
            layer.name = String::from_utf16_lossy(&units).trim_end_matches('\0').to_string();
        } else if tag == b"lsct" {
            section = body.u32()?;
            let mut mode = key;
            if body.left() >= 8 {
                body.take(4)?;
                mode = body.take(4)?;
                layer.style.blend = blend(mode).unwrap_or_default();
            }
            layer.isolated = (section == 1 || section == 2) && mode != b"pass";
        }
    }
    Ok(Record { rect, channels, mask, layer, section })
}

/// Fills `rgba` from one decoded plane. A gray picture spreads over all three colors.
fn put(rgba: &mut [u8], channel: i16, gray: bool, plane: &[u8]) {
    let slots: &[usize] = match (channel, gray) {
        (-1, _) => &[3],
        (0, true) => &[0, 1, 2],
        (0..=2, false) => std::slice::from_ref(&[0, 1, 2][channel as usize]),
        _ => &[],
    };
    for (pixel, &v) in rgba.chunks_exact_mut(4).zip(plane) {
        slots.iter().for_each(|&s| pixel[s] = v);
    }
}

/// The canvas size and the layers, bottom first. Layer ids are `layer-1` upwards.
pub fn read(data: &[u8]) -> Result<(u32, u32, Vec<Layer>)> {
    let mut r = Reader { data, at: 0 };
    if r.take(4)? != b"8BPS" || r.u16()? != 1 {
        return Err(bad("not a PSD file"));
    }
    r.take(6)?;
    let channel_count = r.u16()? as usize;
    let (height, width, depth, mode) = (r.u32()?, r.u32()?, r.u16()?, r.u16()?);
    if depth != 8 || !(mode == 1 || mode == 3) {
        return Err(bad("only 8-bit RGB and grayscale files are supported"));
    }
    let gray = mode == 1;
    r.block()?; // color mode data
    r.block()?; // image resources
    let mut section = r.block()?;

    let mut layers: Vec<Layer> = Vec::new();
    let mut open: Vec<usize> = Vec::new(); // where each unfinished group begins
    if section.left() >= 4 {
        let mut info = section.block()?;
        if info.left() >= 2 {
            let count = (info.u16()? as i16).unsigned_abs();
            let mut records = Vec::new();
            for _ in 0..count {
                records.push(record(&mut info)?);
            }
            for mut rec in records {
                let (w, h) = extent(rec.rect);
                let mut rgba = vec![0u8; w * h * 4];
                rgba.chunks_exact_mut(4).for_each(|p| p[3] = 255);
                let mut mask = None;
                for &(id, len) in &rec.channels {
                    let mut body = Reader { data: info.take(len)?, at: 0 };
                    if id == -2 {
                        if let Some((rect, outside, flags)) = rec.mask {
                            let (mw, mh) = extent(rect);
                            let mut read = Mask::filled(mw as u32, mh as u32, outside);
                            (read.x, read.y, read.disabled) = (rect[1], rect[0], flags & 2 != 0);
                            read.data = body.planes(mw, mh, 1)?;
                            mask = Some(read);
                        }
                    } else if id >= -1 && w * h > 0 {
                        put(&mut rgba, id, gray, &body.planes(w, h, 1)?);
                    }
                }
                if rec.section == 3 {
                    open.push(layers.len());
                    continue;
                }
                let id = format!("layer-{}", layers.len() + 1);
                let mut layer = rec.layer;
                layer.id = id.clone();
                layer.mask = mask.map(Box::new);
                if rec.section == 1 || rec.section == 2 {
                    layer.group = true;
                    (layer.width, layer.height, layer.pixels) = (0, 0, Vec::new());
                    let start = open.pop().unwrap_or(layers.len());
                    for member in layers[start..].iter_mut().filter(|l| l.parent.is_none()) {
                        member.parent = Some(id.clone());
                    }
                } else {
                    (layer.x, layer.y) = (rec.rect[1], rec.rect[0]);
                    (layer.width, layer.height, layer.pixels) = (w as u32, h as u32, std::mem::take(&mut rgba));
                }
                rec.section = 0;
                layers.push(layer);
            }
        }
    }

    if layers.is_empty() {
        // A flat file holds only the merged picture.
        let (w, h) = (width as usize, height as usize);
        let planes = r.planes(w, h, channel_count)?;
        let mut layer = Layer::new_filled("layer-1".into(), "Background".into(), width, height, [0, 0, 0, 255]);
        for (channel, plane) in planes.chunks_exact((w * h).max(1)).enumerate().take(if gray { 1 } else { 3 }) {
            put(&mut layer.pixels, channel as i16, gray, plane);
        }
        layers.push(layer);
    }
    Ok((width, height, layers))
}

fn sized(out: &mut Vec<u8>, body: &[u8]) {
    out.extend((body.len() as u32).to_be_bytes());
    out.extend_from_slice(body);
}

fn tagged(out: &mut Vec<u8>, tag: &[u8; 4], body: &[u8]) {
    out.extend(b"8BIM");
    out.extend_from_slice(tag);
    sized(out, body);
}

/// One layer record, and its channel data appended to `pixels`.
fn write_record(records: &mut Vec<u8>, pixels: &mut Vec<u8>, layer: Option<&Layer>) {
    // `None` is the marker that closes a group, written below its members.
    let section: u32 = match layer {
        None => 3,
        Some(l) if l.group => 1,
        Some(_) => 0,
    };
    let solid = layer.filter(|l| section == 0 && l.adjustment.is_none());
    let (x, y, w, h) = solid.map_or((0, 0, 0, 0), |l| (l.x, l.y, l.width, l.height));
    for v in [y, x, y + h as i32, x + w as i32] {
        records.extend(v.to_be_bytes());
    }
    let mask = layer.and_then(|l| l.mask.as_deref());
    records.extend((4 + u16::from(mask.is_some())).to_be_bytes());
    let mut channel = |records: &mut Vec<u8>, id: i16, plane: Vec<u8>| {
        records.extend(id.to_be_bytes());
        records.extend((plane.len() as u32 + 2).to_be_bytes());
        pixels.extend(0u16.to_be_bytes());
        pixels.extend(plane);
    };
    for (id, slot) in [(-1, 3), (0, 0), (1, 1), (2, 2)] {
        let plane = solid.map_or_else(Vec::new, |l| l.pixels.chunks_exact(4).map(|p| p[slot]).collect());
        channel(records, id, plane);
    }
    if let Some(m) = mask {
        // PSD is given the mask as it looks, so density and feather are kept in the result.
        let shown = (0..m.data.len() as u32).map(|i| m.coverage(m.x + (i % m.width) as i32, m.y + (i / m.width) as i32));
        channel(records, -2, shown.collect());
    }
    let key = layer.map_or(b"norm", |l| KEYS.iter().find(|(m, _)| *m == l.style.blend).map_or(b"norm", |(_, k)| *k));
    let key = if layer.is_some_and(|l| l.group && !l.isolated) { b"pass" } else { key };
    records.extend(b"8BIM");
    records.extend_from_slice(key);
    let opacity = layer.map_or(255, |l| (l.opacity.clamp(0.0, 1.0) * 255.0).round() as u8);
    records.extend([opacity, u8::from(layer.is_some_and(|l| l.clipped)), if layer.is_some_and(|l| !l.visible) { 2 } else { 0 }, 0]);

    let mut extra = Vec::new();
    let mut m_block = Vec::new();
    if let Some(m) = mask {
        for v in [m.y, m.x, m.y + m.height as i32, m.x + m.width as i32] {
            m_block.extend(v.to_be_bytes());
        }
        m_block.extend([m.outside, if m.disabled { 2 } else { 0 }, 0, 0]);
    }
    sized(&mut extra, &m_block);
    sized(&mut extra, &[]);
    let name = layer.map_or("</Layer group>", |l| &l.name);
    let short: Vec<u8> = name.chars().take(31).map(|c| if c.is_ascii() { c as u8 } else { b'?' }).collect();
    extra.push(short.len() as u8);
    extra.extend(&short);
    extra.resize(extra.len() + (4 - (short.len() + 1) % 4) % 4, 0);
    let units: Vec<u16> = name.encode_utf16().collect();
    let mut luni = (units.len() as u32).to_be_bytes().to_vec();
    units.iter().for_each(|u| luni.extend(u.to_be_bytes()));
    luni.resize(luni.len().next_multiple_of(4), 0);
    tagged(&mut extra, b"luni", &luni);
    if section != 0 {
        tagged(&mut extra, b"lsct", &section.to_be_bytes());
    }
    sized(records, &extra);
}

/// `merged` is the flattened RGBA picture that other programs show as a preview.
pub fn write(width: u32, height: u32, layers: &[Layer], merged: &[u8]) -> Vec<u8> {
    let (mut records, mut pixels, mut count) = (Vec::new(), Vec::new(), 0u16);
    let mut open: Vec<&str> = Vec::new();
    for (i, layer) in layers.iter().enumerate() {
        // The chain of groups around this row, outermost first.
        let mut chain = Vec::new();
        let mut up = if layer.group { Some(layer.id.as_str()) } else { layer.parent.as_deref() };
        while let Some(id) = up.filter(|_| chain.len() <= layers.len()) {
            chain.insert(0, id);
            up = layers[i..].iter().find(|l| l.id == id).and_then(|l| l.parent.as_deref());
        }
        for id in chain {
            if !open.contains(&id) {
                open.push(id);
                write_record(&mut records, &mut pixels, None);
                count += 1;
            }
        }
        write_record(&mut records, &mut pixels, Some(layer));
        count += 1;
    }

    let mut info = count.to_be_bytes().to_vec();
    info.extend(records);
    info.extend(pixels);
    info.resize(info.len().next_multiple_of(2), 0);
    let mut section = Vec::new();
    sized(&mut section, &info);
    sized(&mut section, &[]); // global mask

    let mut out = b"8BPS".to_vec();
    out.extend(1u16.to_be_bytes());
    out.extend([0; 6]);
    out.extend(4u16.to_be_bytes());
    out.extend(height.to_be_bytes());
    out.extend(width.to_be_bytes());
    out.extend(8u16.to_be_bytes());
    out.extend(3u16.to_be_bytes());
    sized(&mut out, &[]);
    sized(&mut out, &[]);
    sized(&mut out, &section);
    out.extend(0u16.to_be_bytes());
    for slot in 0..4 {
        out.extend(merged.chunks_exact(4).map(|p| p[slot]));
    }
    out
}
