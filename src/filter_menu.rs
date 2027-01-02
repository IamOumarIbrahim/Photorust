//! The Filter and Image menus, and the dialog that previews a filter's setting.
use eframe::egui;

use super::PhotoRustApp;
use crate::filters::{CURVE_INPUTS, Filter, Turn, curve};

pub(super) struct FilterDialog {
    filter: Filter,
    layer: usize,
    original: Vec<u8>,
    shown: Option<Filter>,
    /// The dialog changes the layer's mask instead of its pixels.
    mask: bool,
    zoom: u32,
    preview: bool,
    /// Levels output black and white.
    output: [u8; 2],
}

impl FilterDialog {
    /// What OK applies.
    fn effective(&self) -> Filter {
        match self.filter {
            Filter::Levels(b, g, w) if self.output != [0, 255] => Filter::LevelsOut(b, g, w, self.output[0], self.output[1]),
            f => f,
        }
    }
}

impl PhotoRustApp {
    pub(super) fn filter_menu(&mut self, ui: &mut egui::Ui) {
        ui.menu_button("Filter", |ui| {
            use Filter::*;
            let last = self.engine.last_filter;
            let name = last.map_or("Last Filter".to_string(), |f| f.label().to_string());
            if ui.add_enabled(last.is_some(), egui::Button::new(name).shortcut_text("Ctrl+Alt+F")).clicked() {
                ui.close_menu();
                let done = self.engine.last_filter_again();
                self.report(done);
            }
            ui.separator();
            self.filter_item(ui, CameraRaw([0; 12]), "");
            if ui.button("Liquify\u{2026}").clicked() {
                ui.close_menu();
                self.start_liquify();
            }
            ui.separator();
            self.filter_item(ui, LensCorrection(0, 0), "");
            let (fg, bg) = (self.fg_color, self.bg_color);
            let clouds = [Clouds([fg[0], fg[1], fg[2]], [bg[0], bg[1], bg[2]])];
            let groups: [(&str, &[Filter]); 7] = [
                ("Distort", &[Pinch(50), Ripple(5, 40), Twirl(90)]),
                ("Render", &clouds),
                ("Blur", &[GaussianBlur(4), BoxBlur(4), MotionBlur(0, 10), SurfaceBlur(5, 15), RadialBlur(10, 0), LensBlur(8)]),
                ("Sharpen", &[UnsharpMask(100), SmartSharpen(100, 2, 10)]),
                ("Noise", &[AddNoise(20), Median(2), DustAndScratches(1, 0), ReduceNoise(6, 60)]),
                ("Pixelate", &[Mosaic(10)]),
                ("Stylize", &[Emboss, FindEdges]),
            ];
            for (name, filters) in groups {
                ui.menu_button(name, |ui| {
                    for &f in filters {
                        self.filter_item(ui, f, "");
                    }
                });
            }
            ui.menu_button("Other", |ui| {
                self.filter_item(ui, HighPass(4), "");
                self.filter_item(ui, Filter::MINIMUM, "");
            });
        });
    }

    pub(super) fn image_menu_items(&mut self, ui: &mut egui::Ui) {
        ui.menu_button("Mode", |ui| {
            if ui.button("Convert to Grayscale").clicked() {
                ui.close_menu();
                match self.engine.convert_to_grayscale() {
                    Ok(()) => self.force_full_upload = true,
                    Err(e) => self.set_status(e.to_string(), true),
                }
            }
        });
        ui.menu_button("Adjustments", |ui| {
            self.filter_item(ui, Filter::Levels(0, 100, 255), "Ctrl+L");
            self.filter_item(ui, Filter::Curves(CURVE_INPUTS), "Ctrl+M");
            self.filter_item(ui, Filter::HueSaturation(0, 0, 0), "Ctrl+U");
            for f in [Filter::BrightnessContrast(0, 0), Filter::Exposure(0), Filter::ColorBalance(0, 0, 0), Filter::BLACK_WHITE, Filter::PHOTO_FILTER, Filter::Vibrance(0, 0, 0, 0), Filter::Light(0, 0, 0, 0, 0, 0), Filter::Grain(25, 25, 50)] {
                self.filter_item(ui, f, "");
            }
            let (fg, bg) = (self.fg_color, self.bg_color);
            self.filter_item(ui, Filter::GradientMap([fg[0], fg[1], fg[2]], [bg[0], bg[1], bg[2]]), "");
            if ui.button("Color Lookup…").clicked() {
                ui.close_menu();
                self.open_native_file_dialog(super::FileDialogKind::Lut);
            }
            self.filter_item(ui, Filter::Invert, "Ctrl+I");
            self.filter_item(ui, Filter::Desaturate, "Ctrl+Shift+U");
        });
        self.filter_item(ui, Filter::AutoTone, "Ctrl+Shift+L");
        self.filter_item(ui, Filter::AutoContrast, "");
        self.filter_item(ui, Filter::AutoColor, "Ctrl+Shift+B");
        ui.separator();
        self.size_menu_items(ui);
        self.canvas_menu_items(ui);
        ui.menu_button("Image Rotation", |ui| {
            for (label, turn) in [("180°", Turn::Half), ("90° Clockwise", Turn::Clockwise), ("90° Counter Clockwise", Turn::CounterClockwise)] {
                if ui.button(label).clicked() {
                    ui.close_menu();
                    match self.engine.rotate_canvas(turn) {
                        Ok(()) => self.force_full_upload = true,
                        Err(e) => self.set_status(e.to_string(), true),
                    }
                }
            }
        });
        ui.separator();
    }

    fn filter_item(&mut self, ui: &mut egui::Ui, filter: Filter, shortcut: &str) {
        let dots = if filter.has_dialog() { "…" } else { "" };
        let button = egui::Button::new(format!("{}{dots}", filter.label())).shortcut_text(shortcut);
        if ui.add(button).clicked() {
            ui.close_menu();
            self.start_filter(filter);
        }
    }

    /// Runs a filter at once, or opens its dialog when it has a setting.
    pub(super) fn start_filter(&mut self, filter: Filter) {
        // Camera Raw has a workspace of its own.
        if matches!(filter, Filter::CameraRaw(_)) {
            self.start_camera_raw();
            return;
        }
        if !filter.has_dialog() {
            self.run_filter(filter);
            return;
        }
        let mask = matches!(filter, Filter::Levels(..) | Filter::HighPass(_) | Filter::MinimumShaped(..)) && self.mask_target();
        let Some(active) = self.engine.active.as_ref() else {
            return;
        };
        if mask && let Some(m) = active.current_layer().and_then(|l| l.mask.as_ref()) {
            self.filter_dialog = Some(FilterDialog { filter, layer: active.active_layer, original: m.data.clone(), shown: None, mask, zoom: 1, preview: true, output: [0, 255] });
            return;
        }
        match active.current_layer() {
            Some(layer) if !layer.pixels_locked() && layer.text.is_none() => {
                self.filter_dialog = Some(FilterDialog { filter, layer: active.active_layer, original: layer.pixels.clone(), shown: None, mask, zoom: 1, preview: true, output: [0, 255] });
            }
            _ => self.set_status("The layer is locked or is a type layer", true),
        }
    }

    fn run_filter(&mut self, filter: Filter) {
        match self.engine.apply_filter(filter) {
            Ok(()) => {
                self.force_full_upload = true;
                self.set_status(format!("{} applied", filter.label()), false);
            }
            Err(e) => self.set_status(e.to_string(), true),
        }
    }

    pub(super) fn render_filter_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.filter_dialog.take() else {
            return;
        };
        let (mut ok, mut cancel) = ctx.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
        // A modal: nothing else can change the layer while its preview is showing.
        egui::Modal::new(egui::Id::new("filter_dialog")).backdrop_color(egui::Color32::from_black_alpha(20)).show(ctx, |ui| {
            let levels = matches!(d.filter, Filter::Levels(..));
            ui.vertical_centered(|ui| ui.strong(d.filter.label()));
            ui.separator();
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(270.0);
                    if matches!(d.filter, Filter::GaussianBlur(_) | Filter::BoxBlur(_) | Filter::HighPass(_) | Filter::MinimumShaped(..))
                        && !d.mask
                        && let Some(layer) = self.engine.active.as_ref().and_then(|a| a.layers.get(d.layer))
                    {
                        preview_box(ui, layer, &mut d.zoom);
                    }
                    if let Filter::BlackWhiteMix(mix) = &mut d.filter {
                        const PRESETS: [(&str, [i16; 6]); 7] = [
                            ("Default", [40, 60, 40, 60, 20, 80]),
                            ("Lighter", [60, 80, 60, 80, 40, 100]),
                            ("Darker", [20, 40, 20, 40, 0, 60]),
                            ("Red Filter", [120, 110, -10, -50, 0, 120]),
                            ("Green Filter", [10, 80, 120, 80, 0, 10]),
                            ("Blue Filter", [0, 0, 0, 110, 150, 110]),
                            ("Infrared", [-40, 200, 140, -20, -60, -40]),
                        ];
                        ui.horizontal(|ui| {
                            ui.menu_button("Preset \u{23f7}", |ui| {
                                for (name, values) in PRESETS {
                                    if ui.button(name).clicked() {
                                        *mix = values;
                                        ui.close_menu();
                                    }
                                }
                            });
                            if ui.button("Auto").clicked()
                                && let Some(layer) = self.engine.active.as_ref().and_then(|a| a.layers.get(d.layer))
                            {
                                // From the colors as they were before the preview.
                                let mut before = layer.clone();
                                before.pixels.clone_from(&d.original);
                                *mix = crate::pattern::auto_black_white(&before);
                            }
                        });
                    }
                    if let Filter::Levels(black, gamma, white) = &mut d.filter {
                        levels_controls(ui, &histogram(&d.original, d.mask), d.mask, [black, white], gamma, &mut d.output);
                    } else {
                        if let Some((name, mut value, low, high)) = d.filter.setting() {
                            let mut changed = false;
                            ui.horizontal(|ui| {
                                ui.label(format!("{name}:"));
                                changed |= ui.add(egui::DragValue::new(&mut value).range(low..=high)).changed();
                                if name == "Radius" {
                                    ui.label("Pixels");
                                }
                            });
                            ui.spacing_mut().slider_width = 250.0;
                            changed |= ui.add(egui::Slider::new(&mut value, low..=high).show_value(false).logarithmic(high > 100)).changed();
                            if changed {
                                d.filter = d.filter.with_setting(value);
                            }
                        }
                        adjustment_controls(ui, &mut d.filter);
                    }
                });
                ui.vertical(|ui| {
                    let size = egui::vec2(86.0, 24.0);
                    ok |= ui.add_sized(size, egui::Button::new("OK")).clicked();
                    cancel |= ui.add_sized(size, egui::Button::new("Cancel")).clicked();
                    if levels && ui.add_sized(size, egui::Button::new("Auto")).clicked() {
                        let (low, high) = auto_levels(&histogram(&d.original, d.mask));
                        d.filter = Filter::Levels(low, 100, high);
                    }
                    ui.checkbox(&mut d.preview, "Preview");
                });
            });
        });
        // Preview once the slider is released, so that large pictures stay responsive.
        let wanted = d.preview && !(ok || cancel) && d.shown != Some(d.effective()) && !ctx.input(|i| i.pointer.any_down());
        let hide = !d.preview && d.shown.is_some();
        if ok || cancel || wanted || hide {
            let shown = wanted.then_some(d.effective());
            if d.mask {
                self.engine.preview_mask_filter(d.layer, &d.original, shown);
            } else {
                self.engine.preview_filter(d.layer, &d.original, shown);
            }
            self.force_full_upload = true;
        }
        if ok && d.mask {
            self.engine.filter_mask(d.effective());
        } else if ok {
            self.run_filter(d.effective());
        } else if !cancel {
            if wanted {
                d.shown = Some(d.effective());
            } else if hide {
                d.shown = None;
            }
            self.filter_dialog = Some(d);
        }
    }
}

/// How many pixels have each brightness.
fn histogram(data: &[u8], mask: bool) -> [u32; 256] {
    let mut bins = [0; 256];
    if mask {
        data.iter().for_each(|&v| bins[usize::from(v)] += 1);
    } else {
        for p in data.chunks(4).filter(|p| p[3] > 0) {
            let luma = (u32::from(p[0]) * 299 + u32::from(p[1]) * 587 + u32::from(p[2]) * 114) / 1000;
            bins[luma as usize] += 1;
        }
    }
    bins
}

/// Input black and white that clip the darkest and lightest 0.1 percent.
fn auto_levels(bins: &[u32; 256]) -> (u8, u8) {
    let clip = bins.iter().sum::<u32>() / 1000;
    let first = |order: &mut dyn Iterator<Item = usize>| {
        let mut seen = 0;
        for i in order {
            seen += bins[i];
            if seen > clip {
                return Some(i);
            }
        }
        None
    };
    let low = first(&mut (0..256)).unwrap_or(0).min(253) as u8;
    let high = first(&mut (0..256).rev()).unwrap_or(255) as u8;
    (low, high.max(low + 2))
}

/// A strip of draggable triangle markers; returns the index and value being dragged.
fn markers(ui: &mut egui::Ui, id: &str, at: &[f32]) -> Option<(usize, f32)> {
    let (r, drag) = ui.allocate_exact_size(egui::vec2(258.0, 12.0), egui::Sense::click_and_drag());
    let left = r.left() + 1.0;
    for (i, v) in at.iter().enumerate() {
        let x = left + v;
        let shade = egui::Color32::from_gray(if i == 0 { 20 } else if i + 1 == at.len() { 245 } else { 128 });
        let points = vec![egui::pos2(x, r.top()), egui::pos2(x + 5.0, r.bottom() - 1.0), egui::pos2(x - 5.0, r.bottom() - 1.0)];
        ui.painter().add(egui::Shape::convex_polygon(points, shade, egui::Stroke::new(1.0_f32, egui::Color32::from_gray(190))));
    }
    let key = ui.id().with(id);
    let value = drag.interact_pointer_pos().map(|p| (p.x - left).clamp(0.0, 255.0))?;
    if drag.drag_started() || drag.clicked() {
        let nearest = (0..at.len()).min_by_key(|&i| (at[i] - value).abs() as i32)?;
        ui.data_mut(|m| m.insert_temp(key, nearest));
    }
    ui.data(|m| m.get_temp::<usize>(key)).map(|i| (i, value))
}

/// Channel, histogram with input levels, and output levels.
fn levels_controls(ui: &mut egui::Ui, bins: &[u32; 256], mask: bool, input: [&mut u8; 2], gamma: &mut u16, output: &mut [u8; 2]) {
    let [black, white] = input;
    ui.horizontal(|ui| {
        ui.label("Channel:");
        ui.strong(if mask { "Layer Mask" } else { "RGB" });
    });
    ui.label("Input Levels:");
    let (r, _) = ui.allocate_exact_size(egui::vec2(258.0, 100.0), egui::Sense::hover());
    ui.painter().rect_filled(r, 0.0, egui::Color32::from_gray(50));
    let top = (*bins.iter().max().unwrap_or(&1)).max(1) as f32;
    for (i, &n) in bins.iter().enumerate() {
        if n > 0 {
            let x = r.left() + 1.5 + i as f32;
            let h = (n as f32 / top).sqrt() * r.height();
            ui.painter().vline(x, r.bottom() - h..=r.bottom(), egui::Stroke::new(1.0_f32, egui::Color32::from_gray(205)));
        }
    }
    // The middle marker sits where an input comes out as middle grey.
    let mid = f32::from(*black) + (f32::from(*white) - f32::from(*black)) * 0.5_f32.powf(f32::from(*gamma) / 100.0);
    match markers(ui, "in", &[f32::from(*black), mid, f32::from(*white)]) {
        Some((0, v)) => *black = (v as u8).min(white.saturating_sub(2)),
        Some((2, v)) => *white = (v as u8).max(black.saturating_add(2)),
        Some((_, v)) => {
            let t = ((v - f32::from(*black)) / (f32::from(*white) - f32::from(*black))).clamp(0.01, 0.99);
            *gamma = (t.ln() / 0.5_f32.ln() * 100.0).round().clamp(10.0, 999.0) as u16;
        }
        None => {}
    }
    ui.horizontal(|ui| {
        ui.add(egui::DragValue::new(black).range(0..=253));
        ui.add_space(70.0);
        let mut g = f32::from(*gamma) / 100.0;
        if ui.add(egui::DragValue::new(&mut g).range(0.1..=9.99).speed(0.01).fixed_decimals(2)).changed() {
            *gamma = (g * 100.0).round() as u16;
        }
        ui.add_space(70.0);
        ui.add(egui::DragValue::new(white).range(2..=255));
    });
    ui.label("Output Levels:");
    let (bar, _) = ui.allocate_exact_size(egui::vec2(258.0, 12.0), egui::Sense::hover());
    for i in 0..256 {
        ui.painter().vline(bar.left() + 1.5 + i as f32, bar.y_range(), egui::Stroke::new(1.0_f32, egui::Color32::from_gray(i as u8)));
    }
    if let Some((i, v)) = markers(ui, "out", &[f32::from(output[0]), f32::from(output[1])]) {
        output[i] = v as u8;
    }
    ui.horizontal(|ui| {
        ui.add(egui::DragValue::new(&mut output[0]));
        ui.add_space(176.0);
        ui.add(egui::DragValue::new(&mut output[1]));
    });
}

/// The middle of the layer, close up, over a checkerboard.
fn preview_box(ui: &mut egui::Ui, layer: &crate::canvas::Layer, zoom: &mut u32) {
    const SIDE: u32 = 200;
    let span = SIDE / *zoom;
    let (x0, y0) = (layer.width.saturating_sub(span) / 2, layer.height.saturating_sub(span) / 2);
    let mut image = egui::ColorImage::new([span as usize; 2], egui::Color32::TRANSPARENT);
    for y in 0..span {
        for x in 0..span {
            let [r, g, b, a] = if x < layer.width && y < layer.height { layer.get_pixel(x0 + x, y0 + y) } else { [0; 4] };
            let back = if (x * *zoom / 8 + y * *zoom / 8) % 2 == 0 { 255.0 } else { 204.0 };
            let k = f32::from(a) / 255.0;
            let over = |c: u8| (f32::from(c) * k + back * (1.0 - k)) as u8;
            image.pixels[(y * span + x) as usize] = egui::Color32::from_rgb(over(r), over(g), over(b));
        }
    }
    let texture = ui.ctx().load_texture("filter-preview", image, egui::TextureOptions::NEAREST);
    ui.vertical_centered(|ui| {
        ui.image((texture.id(), egui::vec2(SIDE as f32, SIDE as f32)));
    });
    ui.horizontal(|ui| {
        ui.add_space(70.0);
        if ui.button("−").on_hover_text("Zoom out").clicked() {
            *zoom = (*zoom / 2).max(1);
        }
        ui.label(format!("{}%", *zoom * 100));
        if ui.button("+").on_hover_text("Zoom in").clicked() {
            *zoom = (*zoom * 2).min(8);
        }
    });
}

pub(super) fn adjustment_controls(ui: &mut egui::Ui, filter: &mut Filter) {
    match filter {
        Filter::Levels(black, gamma, white) => {
            ui.add(egui::Slider::new(black, 0..=253).text("Shadows"));
            let mut mid = f32::from(*gamma) / 100.0;
            if ui.add(egui::Slider::new(&mut mid, 0.1..=9.99).logarithmic(true).text("Midtones")).changed() {
                *gamma = (mid * 100.0).round() as u16;
            }
            ui.add(egui::Slider::new(white, 2..=255).text("Highlights"));
        }
        Filter::HueSaturation(hue, saturation, lightness) => {
            ui.add(egui::Slider::new(hue, -180..=180).text("Hue"));
            ui.add(egui::Slider::new(saturation, -100..=100).text("Saturation"));
            ui.add(egui::Slider::new(lightness, -100..=100).text("Lightness"));
        }
        Filter::Curves(points) => curve_editor(ui, points),
        Filter::CameraRawGlow([amount, range, spread, warmth, direction, motion]) => {
            ui.horizontal(|ui| {
                ui.label("Style");
                ui.selectable_value(motion, 0, "Bloom");
                ui.selectable_value(motion, 1, "Motion");
            });
            for (name, value) in [("Glow", amount), ("Range", range), ("Spread", spread)] {
                raw_slider(ui, name, value, 0..=100);
            }
            raw_slider(ui, "Warmth", warmth, -100..=100);
            ui.add_enabled_ui(*motion == 1, |ui| raw_slider(ui, "Direction", direction, -180..=180));
        }
        Filter::CameraRawMask(v) => {
            let shape = v[0];
            ui.horizontal(|ui| {
                ui.label("Mask");
                ui.selectable_value(&mut v[0], 0, "Linear");
                ui.selectable_value(&mut v[0], 1, "Radial");
            });
            if v[0] != shape {
                // Points that suit the new shape: top to bottom, or a middle ellipse.
                let points = if v[0] == 0 { [50, 0, 50, 100] } else { [25, 25, 75, 75] };
                v[1..5].copy_from_slice(&points);
            }
            let mut inverted = v[6] == 1;
            ui.checkbox(&mut inverted, "Invert");
            v[6] = i16::from(inverted);
            let radial = v[0] == 1;
            let mut edited = Filter::CameraRawMask(*v);
            for (i, (name, value, low, high)) in edited.fields().into_iter().enumerate() {
                // Shape and Invert have their own controls above.
                if i != 0 && i != 6 {
                    ui.add_enabled_ui(i != 5 || radial, |ui| raw_slider(ui, name, value, low..=high));
                }
            }
            if let Filter::CameraRawMask(values) = edited {
                *v = values;
            }
        }
        Filter::CameraRawRange(v) => {
            let mut inverted = v[3] == 1;
            ui.checkbox(&mut inverted, "Invert");
            v[3] = i16::from(inverted);
            let mut edited = Filter::CameraRawRange(*v);
            for (i, (name, value, low, high)) in edited.fields().into_iter().enumerate() {
                if i != 3 {
                    raw_slider(ui, name, value, low..=high);
                }
            }
            if let Filter::CameraRawRange(values) = edited {
                // The ends push each other rather than cross.
                let crossed = values[0] > values[1];
                let moved_low = values[0] != v[0];
                *v = values;
                if crossed && moved_low {
                    v[1] = v[0];
                } else if crossed {
                    v[0] = v[1];
                }
            }
        }
        Filter::CameraRawColor(v) => {
            let mut rgb = [v[0], v[1], v[2]].map(|n| n as u8);
            ui.horizontal(|ui| {
                ui.label("Color");
                if ui.color_edit_button_srgb(&mut rgb).changed() {
                    v[..3].copy_from_slice(&rgb.map(i16::from));
                }
            });
            let mut inverted = v[4] == 1;
            ui.checkbox(&mut inverted, "Invert");
            v[4] = i16::from(inverted);
            let mut edited = Filter::CameraRawColor(*v);
            for (name, value, low, high) in edited.fields().into_iter().skip(3).filter(|(name, ..)| *name != "Invert") {
                raw_slider(ui, name, value, low..=high);
            }
            if let Filter::CameraRawColor(values) = edited {
                *v = values;
            }
        }
        Filter::CameraRawMix(curve, mixer) => {
            ui.strong("Curve");
            for (name, value) in ["Shadows", "Darks", "Lights", "Highlights"].into_iter().zip(curve) {
                raw_slider(ui, name, value, -100..=100);
            }
            ui.strong("Color Mixer");
            for ((name, _), values) in crate::filters::MIXER.into_iter().zip(mixer) {
                ui.collapsing(name, |ui| {
                    for (label, value) in ["Hue", "Saturation", "Luminance"].into_iter().zip(values) {
                        raw_slider(ui, label, value, -100..=100);
                    }
                });
            }
        }
        Filter::BlackWhiteMix(_) | Filter::BlackWhiteTint(..) | Filter::PhotoFilterColor(..) | Filter::MinimumShaped(..) | Filter::GradientFill(..) | Filter::GradientRamp(_) => {
            super::adjust_controls::controls(ui, filter);
        }
        Filter::CameraRaw(_) => {
            let mut fields: Vec<_> = filter.fields().into_iter().map(Some).collect();
            let sections: [(&str, &[usize]); 3] = [("Light", &[2, 3, 4, 5, 6, 7]), ("Color", &[0, 1, 8, 9]), ("Detail", &[10, 11])];
            for (title, rows) in sections {
                egui::CollapsingHeader::new(title).default_open(true).show(ui, |ui| {
                    for &row in rows {
                        if let Some((name, value, low, high)) = fields[row].take() {
                            raw_slider(ui, name, value, low..=high);
                        }
                    }
                });
            }
        }
        other => {
            for (name, value, low, high) in other.fields() {
                ui.add(egui::Slider::new(value, low..=high).text(name));
            }
        }
    }
}

/// A Camera Raw row: the name, its value at the right, and a full-width slider below.
pub(super) fn raw_slider(ui: &mut egui::Ui, name: &str, value: &mut i16, range: std::ops::RangeInclusive<i16>) {
    // Values kept in hundredths are shown as decimals.
    let (name, hundredths) = name.strip_suffix(" ×100").map_or((name, false), |short| (short, true));
    // Sliders centred on zero go back to it on a double click.
    let centred = *range.start() < 0;
    let mut reset = false;
    ui.horizontal(|ui| {
        reset = ui.add(egui::Label::new(name).sense(egui::Sense::click())).double_clicked();
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let mut number = egui::DragValue::new(value).range(range.clone());
            if hundredths {
                number = number
                    .custom_formatter(|v, _| format!("{:.2}", v / 100.0))
                    .custom_parser(|text| text.parse::<f64>().ok().map(|v| v * 100.0));
            }
            ui.add(number);
        });
    });
    ui.spacing_mut().slider_width = ui.available_width() - 10.0;
    reset |= ui.add(egui::Slider::new(value, range).show_value(false)).double_clicked();
    if reset && centred {
        *value = 0;
    }
}

/// A grid with the curve; each of the five points is dragged up or down.
fn curve_editor(ui: &mut egui::Ui, points: &mut [u8; 5]) {
    use egui::{Color32, Pos2, Sense, Stroke};
    let (r, drag) = ui.allocate_exact_size(egui::Vec2::splat(256.0), Sense::click_and_drag());
    let at = |x: f32, y: f32| Pos2::new(r.left() + x / 255.0 * r.width(), r.bottom() - y / 255.0 * r.height());
    let p = ui.painter();
    p.rect_filled(r, 0.0, Color32::from_gray(40));
    let grid = Stroke::new(1.0_f32, Color32::from_gray(70));
    for i in 0..=4 {
        let v = i as f32 * 63.75;
        p.line_segment([at(v, 0.0), at(v, 255.0)], grid);
        p.line_segment([at(0.0, v), at(255.0, v)], grid);
    }
    p.line_segment([at(0.0, 0.0), at(255.0, 255.0)], grid);
    if let Some(pos) = drag.interact_pointer_pos() {
        let x = (pos.x - r.left()) / r.width() * 255.0;
        let nearest = (0..5).min_by_key(|&i| (f32::from(CURVE_INPUTS[i]) - x).abs() as i32).unwrap_or(0);
        points[nearest] = ((r.bottom() - pos.y) / r.height() * 255.0).clamp(0.0, 255.0) as u8;
    }
    let line = curve(*points).iter().enumerate().map(|(x, &y)| at(x as f32, f32::from(y))).collect();
    p.add(egui::Shape::line(line, Stroke::new(1.5_f32, Color32::WHITE)));
    for (x, y) in CURVE_INPUTS.into_iter().zip(*points) {
        p.circle_filled(at(f32::from(x), f32::from(y)), 4.0, Color32::WHITE);
    }
}
