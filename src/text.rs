//! Editable text: a style per character, layout, and vector rendering. No GUI code.
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use ab_glyph::{Font, FontRef, OutlineCurve};
use ab_glyph_rasterizer::{Point, Rasterizer};
use serde::{Deserialize, Serialize};

use crate::canvas::Layer;
use crate::retouch::UI_FONT;

pub const DEFAULT_FAMILY: &str = "Source Sans 3";

/// The character that is drawn for `c` in this style.
fn shown(c: char, style: &CharStyle) -> char {
    if style.all_caps { c.to_uppercase().next().unwrap_or(c) } else { c }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CharStyle {
    pub family: String,
    /// Em size in text pixels.
    pub size: f32,
    pub color: [u8; 4],
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    /// Extra space after the character in thousandths of an em.
    pub tracking: f32,
    pub baseline_shift: f32,
    /// 1.0 is the font's own width and height.
    pub h_scale: f32,
    pub v_scale: f32,
    /// Extra space after this character alone, in thousandths of an em.
    pub kerning: f32,
    /// Bold and italic made from the regular outline.
    pub faux_bold: bool,
    pub faux_italic: bool,
    pub all_caps: bool,
}

impl Default for CharStyle {
    fn default() -> Self {
        Self {
            family: DEFAULT_FAMILY.into(),
            size: 48.0,
            color: [0, 0, 0, 255],
            bold: false,
            italic: false,
            underline: false,
            strike: false,
            tracking: 0.0,
            baseline_shift: 0.0,
            h_scale: 1.0,
            v_scale: 1.0,
            kerning: 0.0,
            faux_bold: false,
            faux_italic: false,
            all_caps: false,
        }
    }
}

/// Text to canvas: `(a x + c y + e, b x + d y + f)`.
pub type Matrix = [f32; 6];

/// `second` applied after `first`.
pub fn then(first: Matrix, second: Matrix) -> Matrix {
    let [a, b, c, d, e, f] = first;
    let [g, h, i, j, k, l] = second;
    [g * a + i * b, h * a + j * b, g * c + i * d, h * c + j * d, g * e + i * f + k, h * e + j * f + l]
}

pub fn apply(m: Matrix, (x, y): (f32, f32)) -> (f32, f32) {
    (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
}

pub fn invert(m: Matrix) -> Option<Matrix> {
    let [a, b, c, d, e, f] = m;
    let det = a * d - b * c;
    (det.abs() > 1e-6).then(|| [d / det, -b / det, -c / det, a / det, (c * f - d * e) / det, (b * e - a * f) / det])
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextData {
    pub text: String,
    /// One entry per `char` of `text`.
    pub styles: Vec<CharStyle>,
    pub matrix: Matrix,
    /// 0 left, 1 center, 2 right of the anchor point.
    #[serde(default)]
    pub align: u8,
    /// Line spacing in pixels; `None` follows the font size.
    #[serde(default)]
    pub leading: Option<f32>,
    /// Width and height of a text box that wraps its lines; `None` is point text.
    #[serde(default)]
    pub boxed: Option<[f32; 2]>,
}

#[derive(Debug, Clone, Copy)]
pub struct Line {
    /// Character range, without the line break.
    pub start: usize,
    pub end: usize,
    pub top: f32,
    pub baseline: f32,
    pub bottom: f32,
}

pub struct Layout {
    /// Caret x for every position `0..=len`.
    pub x: Vec<f32>,
    pub lines: Vec<Line>,
}

impl Layout {
    pub fn line_of(&self, index: usize) -> usize {
        self.lines.iter().position(|l| index <= l.end).unwrap_or(self.lines.len() - 1)
    }

    /// The caret position closest to a point in text coordinates.
    pub fn hit(&self, (x, y): (f32, f32)) -> usize {
        let line = self.lines.iter().find(|l| y < l.bottom).unwrap_or_else(|| &self.lines[self.lines.len() - 1]);
        (line.start..=line.end).min_by(|&a, &b| (self.x[a] - x).abs().total_cmp(&(self.x[b] - x).abs())).unwrap_or(line.start)
    }
}

struct Fonts {
    db: fontdb::Database,
    /// Font files already read; kept for the life of the program.
    loaded: Mutex<HashMap<fontdb::ID, (&'static [u8], u32)>>,
}

fn fonts() -> &'static Fonts {
    static FONTS: OnceLock<Fonts> = OnceLock::new();
    FONTS.get_or_init(|| {
        let mut db = fontdb::Database::new();
        db.load_font_data(UI_FONT.to_vec());
        db.load_system_fonts();
        Fonts { db, loaded: Default::default() }
    })
}

/// Installed font families in name order.
pub fn families() -> &'static [String] {
    static NAMES: OnceLock<Vec<String>> = OnceLock::new();
    NAMES.get_or_init(|| {
        let mut names: Vec<String> = fonts().db.faces().filter_map(|f| f.families.first().map(|n| n.0.clone())).collect();
        names.sort_by_key(|n| n.to_lowercase());
        names.dedup();
        names
    })
}

pub const FONT_CLASSES: [&str; 5] = ["All Classes", "Serif", "Sans Serif", "Monospace", "Script"];

/// Whether a family name contains `search` and looks like the class, judged by its name.
pub fn font_matches(name: &str, search: &str, class: usize) -> bool {
    let n = name.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| n.contains(w));
    let sans = has(&["sans"]);
    n.contains(&search.to_lowercase())
        && match class {
            1 => !sans && has(&["serif", "times", "georgia", "garamond"]),
            2 => sans,
            3 => has(&["mono", "code", "courier"]),
            4 => has(&["script", "hand", "cursive"]),
            _ => true,
        }
}

/// The face for a style, and whether bold and italic have to be imitated.
fn face(style: &CharStyle) -> (FontRef<'static>, bool, bool) {
    let all = fonts();
    let query = fontdb::Query {
        families: &[fontdb::Family::Name(&style.family), fontdb::Family::Name(DEFAULT_FAMILY)],
        weight: if style.bold { fontdb::Weight::BOLD } else { fontdb::Weight::NORMAL },
        style: if style.italic { fontdb::Style::Italic } else { fontdb::Style::Normal },
        ..Default::default()
    };
    let found = all.db.query(&query).and_then(|id| {
        let info = all.db.face(id)?;
        let fake_bold = style.bold && info.weight.0 < 600;
        let fake_italic = style.italic && info.style == fontdb::Style::Normal;
        let mut loaded = all.loaded.lock().unwrap_or_else(|e| e.into_inner());
        let (data, index) = *match loaded.entry(id) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(e) => {
                let read = all.db.with_face_data(id, |data, index| (&*Vec::leak(data.to_vec()), index))?;
                e.insert(read)
            }
        };
        Some((FontRef::try_from_slice_and_index(data, index).ok()?, fake_bold, fake_italic))
    });
    found.unwrap_or_else(|| {
        let bundled = FontRef::try_from_slice(UI_FONT).expect("the bundled font is valid");
        (bundled, style.bold, style.italic)
    })
}

/// Font units to text pixels.
fn unit(font: &FontRef, size: f32) -> f32 {
    size / font.units_per_em().unwrap_or(1000.0)
}

impl TextData {
    pub fn new(at: (f32, f32), align: u8) -> Self {
        Self { text: String::new(), styles: Vec::new(), matrix: [1.0, 0.0, 0.0, 1.0, at.0, at.1], align, leading: None, boxed: None }
    }

    pub fn len(&self) -> usize {
        self.styles.len()
    }

    pub fn is_empty(&self) -> bool {
        self.styles.is_empty()
    }

    fn byte(&self, index: usize) -> usize {
        self.text.char_indices().nth(index).map_or(self.text.len(), |(b, _)| b)
    }

    /// Replaces the characters in `from..to` with `with`, all in `style`.
    pub fn replace(&mut self, from: usize, to: usize, with: &str, style: &CharStyle) {
        let (a, b) = (self.byte(from), self.byte(to));
        self.text.replace_range(a..b, with);
        self.styles.splice(from..to, with.chars().map(|_| style.clone()));
    }

    pub fn slice(&self, from: usize, to: usize) -> &str {
        &self.text[self.byte(from)..self.byte(to)]
    }

    /// Where character `i` starts and where the pen is after it.
    fn advance<'a>(&'a self, chars: &[char], i: usize, mut pen: f32, previous: &mut Option<(ab_glyph::GlyphId, &'a String)>) -> (f32, f32) {
        let s = &self.styles[i];
        let font = face(s).0;
        let k = unit(&font, s.size) * s.h_scale;
        let glyph = font.glyph_id(shown(chars[i], s));
        if let Some((p, family)) = *previous
            && family == &s.family
        {
            pen += font.kern_unscaled(p, glyph) * k;
        }
        *previous = Some((glyph, &s.family));
        (pen, pen + font.h_advance_unscaled(glyph) * k + (s.tracking + s.kerning) * s.size / 1000.0)
    }

    /// The character that ends the line begun at `start`: the last space that
    /// fits, or the last character that fits when one word fills the line.
    fn wrap(&self, chars: &[char], start: usize, end: usize, width: f32) -> usize {
        let (mut pen, mut previous, mut space) = (0.0, None, None);
        for i in start..end {
            pen = self.advance(chars, i, pen, &mut previous).1;
            if pen > width && chars[i] == ' ' {
                return i;
            }
            if pen > width && i > start {
                // The line ends on its last character, which is still drawn.
                return space.unwrap_or_else(|| (i - 1).max(start + 1));
            }
            if chars[i] == ' ' {
                space = Some(i);
            }
        }
        end
    }

    /// `empty` gives the height of lines that hold no characters.
    pub fn layout(&self, empty: &CharStyle) -> Layout {
        let chars: Vec<char> = self.text.chars().collect();
        let mut x = vec![0.0; chars.len() + 1];
        let mut lines: Vec<Line> = Vec::new();
        let (mut start, mut baseline) = (0, 0.0);
        loop {
            let mut end = chars[start..].iter().position(|&c| c == '\n').map_or(chars.len(), |p| start + p);
            if let Some([width, _]) = self.boxed {
                end = self.wrap(&chars, start, end, width);
            }
            let styles: Vec<&CharStyle> =
                if start == end { vec![self.styles.get(start).unwrap_or(empty)] } else { self.styles[start..end].iter().collect() };
            let (mut up, mut down, mut size) = (0.0f32, 0.0f32, 0.0f32);
            for s in &styles {
                let font = face(s).0;
                let k = unit(&font, s.size) * s.v_scale;
                up = up.max(font.ascent_unscaled() * k);
                down = down.max(-font.descent_unscaled() * k);
                size = size.max(s.size);
            }
            baseline = if lines.is_empty() { up } else { baseline + self.leading.unwrap_or(size * 1.2) };
            let mut pen = 0.0;
            let mut previous = None;
            for i in start..end {
                let (at, next) = self.advance(&chars, i, pen, &mut previous);
                (x[i], pen) = (at, next);
            }
            x[end] = pen;
            // Point text is aligned on its anchor, box text within its width.
            let shift = (pen - self.boxed.map_or(0.0, |b| b[0])) * f32::from(self.align) * 0.5;
            x[start..=end].iter_mut().for_each(|v| *v -= shift);
            lines.push(Line { start, end, top: baseline - up, baseline, bottom: baseline + down });
            if end == chars.len() {
                return Layout { x, lines };
            }
            start = end + 1;
        }
    }

    /// Redraws `layer` from this text, on a buffer that covers the canvas and the text.
    pub fn render(&self, layer: &mut Layer, cw: u32, ch: u32) {
        let layout = self.layout(&CharStyle::default());
        let mut shapes: Vec<(Vec<[(f32, f32); 4]>, [u8; 4], f32)> = Vec::new();
        for (c, (i, line)) in self.text.chars().zip((0..).map(|i| (i, layout.lines[layout.line_of(i)]))) {
            // Lines that do not fit a text box are hidden.
            if c == '\n' || self.boxed.is_some_and(|b| line.bottom > b[1] + 0.5) {
                continue;
            }
            let s = &self.styles[i];
            let (font, fake_bold, fake_italic) = face(s);
            let (fake_bold, fake_italic) = (fake_bold || s.faux_bold, fake_italic || s.faux_italic);
            let c = shown(c, s);
            let k = unit(&font, s.size);
            let (left, base) = (layout.x[i], line.baseline - s.baseline_shift);
            let shear = if fake_italic { 0.21 } else { 0.0 };
            let place = |p: ab_glyph::Point| apply(self.matrix, (left + (p.x + shear * p.y) * k * s.h_scale, base - p.y * k * s.v_scale));
            // Every curve is stored as a cubic; lines repeat their ends.
            let mut curves: Vec<[(f32, f32); 4]> = font
                .outline(font.glyph_id(c))
                .map(|o| o.curves)
                .unwrap_or_default()
                .iter()
                .map(|curve| match *curve {
                    OutlineCurve::Line(a, b) => [place(a), place(a), place(b), place(b)],
                    OutlineCurve::Quad(a, q, b) => {
                        let mix = |end: ab_glyph::Point| ab_glyph::point(end.x + (q.x - end.x) * 2.0 / 3.0, end.y + (q.y - end.y) * 2.0 / 3.0);
                        [place(a), place(mix(a)), place(mix(b)), place(b)]
                    }
                    OutlineCurve::Cubic(a, q, r, b) => [place(a), place(q), place(r), place(b)],
                })
                .collect();
            let bold = if fake_bold { s.size * 0.03 } else { 0.0 };
            let right = layout.x[i] + font.h_advance_unscaled(font.glyph_id(c)) * k * s.h_scale;
            for (on, at) in [(s.underline, base + s.size * 0.12), (s.strike, base - s.size * 0.27)] {
                if on {
                    let thick = (s.size / 18.0).max(1.0);
                    let corners = [(left, at), (right, at), (right, at + thick), (left, at + thick)].map(|p| apply(self.matrix, p));
                    let bar = (0..4).map(|n| {
                        let (a, b) = (corners[n], corners[(n + 1) % 4]);
                        [a, a, b, b]
                    });
                    shapes.push((bar.collect(), s.color, 0.0));
                }
            }
            if !curves.is_empty() {
                curves.shrink_to_fit();
                shapes.push((curves, s.color, bold));
            }
        }

        let bounds = |curves: &[[(f32, f32); 4]]| {
            curves.iter().flatten().fold((f32::MAX, f32::MAX, f32::MIN, f32::MIN), |b, p| (b.0.min(p.0), b.1.min(p.1), b.2.max(p.0), b.3.max(p.1)))
        };
        // Limits keep a huge size or a wild scale from asking for an absurd buffer.
        let limit = 16384.0;
        let (mut x0, mut y0, mut x1, mut y1) = (0.0f32, 0.0f32, cw as f32, ch as f32);
        for (curves, _, bold) in &shapes {
            let b = bounds(curves);
            (x0, y0) = (x0.min(b.0).max(-limit), y0.min(b.1).max(-limit));
            (x1, y1) = (x1.max(b.2 + bold).min(limit), y1.max(b.3).min(limit));
        }
        let (x0, y0) = (x0.floor() as i32, y0.floor() as i32);
        let (w, h) = ((x1.ceil() as i32 - x0) as u32, (y1.ceil() as i32 - y0) as u32);
        (layer.x, layer.y, layer.width, layer.height) = (x0, y0, w, h);
        layer.pixels = vec![0; w as usize * h as usize * 4];

        for (curves, colour, bold) in shapes {
            let b = bounds(&curves);
            let (gx, gy) = (b.0.floor(), b.1.floor());
            let (gw, gh) = (((b.2 + bold).ceil() - gx) as usize + 1, (b.3.ceil() - gy) as usize + 1);
            if gw > 8192 || gh > 8192 {
                continue;
            }
            let mut cover = vec![0.0f32; gw * gh];
            // Imitated bold draws the shape twice, slightly apart.
            for offset in [0.0, bold] {
                let mut raster = Rasterizer::new(gw, gh);
                let point = |p: (f32, f32)| Point { x: p.0 - gx + offset, y: p.1 - gy };
                for c in &curves {
                    if c[0] == c[1] && c[2] == c[3] {
                        raster.draw_line(point(c[0]), point(c[3]));
                    } else {
                        raster.draw_cubic(point(c[0]), point(c[1]), point(c[2]), point(c[3]));
                    }
                }
                raster.for_each_pixel(|i, a| cover[i] = cover[i].max(a.min(1.0)));
                if bold == 0.0 {
                    break;
                }
            }
            for (i, a) in cover.into_iter().enumerate() {
                let (px, py) = (gx as i32 + (i % gw) as i32 - x0, gy as i32 + (i / gw) as i32 - y0);
                if a > 0.0 && px >= 0 && py >= 0 {
                    layer.blend_pixel(px as u32, py as u32, colour, a);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(text: &str) -> TextData {
        let mut t = TextData::new((10.0, 10.0), 0);
        t.replace(0, 0, text, &CharStyle { color: [255, 0, 0, 255], ..Default::default() });
        t
    }

    fn has(layer: &Layer, rgb: [u8; 3]) -> bool {
        layer.pixels.chunks_exact(4).any(|p| p[..3] == rgb && p[3] > 200)
    }

    #[test]
    fn each_character_keeps_its_own_color_and_the_text_stays_editable() {
        let mut t = word("HH");
        t.styles[1].color = [0, 0, 255, 255];
        let mut layer = Layer::new_transparent("t".into(), "t".into(), 200, 100);
        t.render(&mut layer, 200, 100);
        assert!(has(&layer, [255, 0, 0]) && has(&layer, [0, 0, 255]));
        t.replace(1, 2, "é!", &t.styles[0].clone());
        assert_eq!((t.text.as_str(), t.len()), ("Hé!", 3));
    }

    #[test]
    fn all_caps_measures_as_capitals_and_kerning_adds_thousandths_of_an_em() {
        let end = |t: &TextData| t.layout(&CharStyle::default()).x[t.len()] - t.layout(&CharStyle::default()).x[0];
        let mut small = word("ab");
        small.styles.iter_mut().for_each(|s| s.all_caps = true);
        assert_eq!(end(&small), end(&word("AB")));
        assert_eq!(small.text, "ab");
        let mut kerned = word("AB");
        let before = end(&kerned);
        kerned.styles[0].kerning = 500.0;
        assert!((end(&kerned) - before - 24.0).abs() < 0.01);
    }

    #[test]
    fn layout_places_carets_in_order_and_hit_testing_finds_them() {
        let t = word("ab\ncd");
        let l = t.layout(&CharStyle::default());
        assert_eq!(l.lines.len(), 2);
        assert!(l.x[0] < l.x[1] && l.x[1] < l.x[2]);
        assert!(l.lines[1].baseline > l.lines[0].baseline);
        assert_eq!(l.hit((l.x[4], l.lines[1].baseline)), 4);
    }

    #[test]
    fn box_text_wraps_at_spaces_and_breaks_long_words() {
        let ranges = |t: &TextData| t.layout(&CharStyle::default()).lines.iter().map(|l| (l.start, l.end)).collect::<Vec<_>>();
        let width = |s: &str| *word(s).layout(&CharStyle::default()).x.last().unwrap();
        let mut t = word("aaa bbb ccc");
        t.boxed = Some([width("aaa bbb") + 1.0, 500.0]);
        assert_eq!(ranges(&t), [(0, 7), (8, 11)]);
        // A word wider than the box breaks inside: the last glyph of a line ends it.
        let mut long = word("mmmmm");
        long.boxed = Some([width("mm") + 1.0, 500.0]);
        assert_eq!(ranges(&long), [(0, 1), (2, 3), (4, 5)]);
        t.align = 2;
        let l = t.layout(&CharStyle::default());
        assert!((l.x[7] - (width("aaa bbb") + 1.0)).abs() < 0.01);
    }

    #[test]
    fn matrices_compose_and_invert() {
        let m = then([2.0, 0.0, 0.0, 2.0, 0.0, 0.0], [1.0, 0.0, 0.0, 1.0, 5.0, 7.0]);
        assert_eq!(apply(m, (1.0, 1.0)), (7.0, 9.0));
        assert_eq!(apply(invert(m).unwrap(), (7.0, 9.0)), (1.0, 1.0));
    }
}

#[cfg(test)]
mod font_class_tests {
    use super::font_matches;

    #[test]
    fn search_and_class_narrow_the_list() {
        assert!(font_matches("Noto Sans Mono", "noto", 3));
        assert!(font_matches("Noto Serif", "", 1));
        assert!(!font_matches("Source Sans 3", "", 1));
        assert!(!font_matches("Noto Serif", "sans", 0));
    }
}
