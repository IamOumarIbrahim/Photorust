//! Filter > Camera Raw: a large preview beside every Camera Raw control.
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Vec2};

use super::PhotoRustApp;
use crate::canvas::Layer;
use crate::filters::Filter;

/// The longest side of the preview, in pixels.
const PREVIEW: u32 = 1200;
const GLOW_OFF: [i16; 6] = [0, 30, 50, 0, 0, 0];
/// New masks: placed, but with every adjustment at zero.
pub(super) const GRADIENT: Filter = Filter::CameraRawMask([0, 50, 0, 50, 100, 50, 0, 0, 0, 0, 0]);
const RANGE: Filter = Filter::CameraRawRange([70, 100, 20, 0, 0, 0, 0, 0]);

pub(super) struct Workspace {
    /// The layer, shrunk for the preview.
    source: Layer,
    pub(super) basic: [i16; 12],
    pub(super) curve: [i16; 4],
    pub(super) mixer: [[i16; 3]; 8],
    pub(super) glow: [i16; 6],
    /// A gradient or range mask with its own adjustments.
    pub(super) mask: Option<Filter>,
    /// Where the preview picture was drawn.
    pub(super) placed: Rect,
    /// Where a drag on the preview began.
    drag_from: Option<Pos2>,
    /// Show the layer as it was.
    before: bool,
    shown: Option<(Vec<Filter>, Layer, egui::TextureHandle)>,
}

impl Workspace {
    /// The edits that change something, in the order they are applied.
    fn filters(&self) -> Vec<Filter> {
        let mut out = Vec::new();
        if self.basic != [0; 12] {
            out.push(Filter::CameraRaw(self.basic));
        }
        if self.curve != [0; 4] || self.mixer != [[0; 3]; 8] {
            out.push(Filter::CameraRawMix(self.curve, self.mixer));
        }
        match self.mask {
            Some(m @ Filter::CameraRawMask([shape, x0, y0, x1, y1, .., e, c, t, sat])) => {
                let sized = if shape == 0 { (x0, y0) != (x1, y1) } else { x0 != x1 && y0 != y1 };
                if sized && [e, c, t, sat] != [0; 4] {
                    out.push(m);
                }
            }
            Some(m @ Filter::CameraRawRange([.., e, c, t, sat])) if [e, c, t, sat] != [0; 4] => out.push(m),
            _ => {}
        }
        if self.glow[0] > 0 {
            out.push(Filter::CameraRawGlow(self.glow));
        }
        out
    }
}

impl PhotoRustApp {
    pub(super) fn start_camera_raw(&mut self) {
        let Some(layer) = self.engine.active.as_ref().and_then(|a| a.current_layer()) else {
            return;
        };
        if layer.pixels_locked() || layer.text.is_some() || layer.adjustment.is_some() || layer.group || layer.width == 0 || layer.height == 0 {
            self.set_status("The layer is locked or is a type layer", true);
            return;
        }
        let mut source = layer.clone();
        let longest = layer.width.max(layer.height);
        if longest > PREVIEW {
            let shrink = |side: u32| (side * PREVIEW / longest).max(1);
            if let Some(full) = image::ImageBuffer::<image::Rgba<u8>, _>::from_raw(layer.width, layer.height, layer.pixels.as_slice()) {
                source.pixels = image::imageops::thumbnail(&full, shrink(layer.width), shrink(layer.height)).into_raw();
                (source.width, source.height) = (shrink(layer.width), shrink(layer.height));
            }
        }
        self.camera_raw = Some(Workspace { source, basic: [0; 12], curve: [0; 4], mixer: [[0; 3]; 8], glow: GLOW_OFF, mask: None, placed: Rect::NOTHING, drag_from: None, before: false, shown: None });
    }

    pub(super) fn render_camera_raw(&mut self, ctx: &egui::Context) {
        let Some(mut w) = self.camera_raw.take() else {
            return;
        };
        let (mut ok, mut cancel) = ctx.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
        let selected = self.engine.active.as_ref().is_some_and(|a| a.selection.is_some());
        let room = ctx.screen_rect().size() - Vec2::new(40.0, 40.0);
        egui::Modal::new(egui::Id::new("camera_raw")).show(ctx, |ui| {
            ui.set_width(room.x);
            ui.vertical_centered(|ui| ui.strong("Camera Raw"));
            ui.separator();
            // Worked out again once the slider is let go, to keep dragging smooth.
            let wanted = if w.before { Vec::new() } else { w.filters() };
            if w.shown.as_ref().is_none_or(|(made, ..)| *made != wanted && !ctx.input(|i| i.pointer.any_down())) {
                let mut picture = w.source.clone();
                for filter in &wanted {
                    filter.apply(&mut picture);
                }
                let image = egui::ColorImage::from_rgba_unmultiplied([picture.width as usize, picture.height as usize], &picture.pixels);
                let texture = ui.ctx().load_texture("camera-raw", image, egui::TextureOptions::LINEAR);
                w.shown = Some((wanted, picture, texture));
                ui.ctx().request_repaint();
            }
            let Some((_, picture, texture)) = &w.shown else { return };
            let height = (room.y - 60.0).max(200.0);
            ui.horizontal_top(|ui| {
                let (area, response) = ui.allocate_exact_size(Vec2::new((room.x - 340.0).max(100.0), height), Sense::click_and_drag());
                let size = Vec2::new(picture.width as f32, picture.height as f32);
                let zoom = (area.width() / size.x).min(area.height() / size.y);
                let placed = Rect::from_center_size(area.center(), size * zoom);
                ui.painter().rect_filled(area, 0.0, Color32::from_gray(30));
                ui.painter().image(texture.id(), placed, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                w.placed = placed;
                if let Some(Filter::CameraRawMask(v)) = &mut w.mask {
                    place(ui, &response, placed, &mut w.drag_from, v);
                    outline(&ui.painter_at(area), placed, v);
                }
                let under = response.hover_pos().filter(|p| placed.contains(*p)).and_then(|p| {
                    let p = (p - placed.min) / zoom;
                    super::extras_ui::readout(picture, picture.x + p.x as i32, picture.y + p.y as i32)
                });
                ui.vertical(|ui| {
                    ui.set_width(320.0);
                    super::extras_ui::rgb_histogram(ui, &picture.pixels);
                    ui.label(under.map_or_else(|| "R \u{2013}  G \u{2013}  B \u{2013}".to_string(), |[r, g, b]| format!("R {r}  G {g}  B {b}")));
                    ui.checkbox(&mut w.before, "Show original");
                    if selected {
                        ui.label("OK changes only the selection.");
                    }
                    ui.separator();
                    egui::ScrollArea::vertical().max_height((height - 220.0).max(80.0)).auto_shrink([false, false]).show(ui, |ui| {
                        let mut basic = Filter::CameraRaw(w.basic);
                        super::filter_menu::adjustment_controls(ui, &mut basic);
                        if let Filter::CameraRaw(values) = basic {
                            w.basic = values;
                        }
                        ui.collapsing("Curve and Color Mixer", |ui| {
                            let mut mix = Filter::CameraRawMix(w.curve, w.mixer);
                            super::filter_menu::adjustment_controls(ui, &mut mix);
                            if let Filter::CameraRawMix(curve, mixer) = mix {
                                (w.curve, w.mixer) = (curve, mixer);
                            }
                        });
                        ui.collapsing("Mask", |ui| {
                            ui.horizontal(|ui| {
                                if ui.selectable_label(w.mask.is_none(), "None").clicked() {
                                    w.mask = None;
                                }
                                for (name, new) in [("Gradient", GRADIENT), ("Range", RANGE)] {
                                    let chosen = w.mask.is_some_and(|m| std::mem::discriminant(&m) == std::mem::discriminant(&new));
                                    if ui.selectable_label(chosen, name).clicked() && !chosen {
                                        w.mask = Some(new);
                                    }
                                }
                            });
                            if let Some(mask) = &mut w.mask {
                                if matches!(mask, Filter::CameraRawMask(_)) {
                                    ui.label("Drag on the picture to place it.");
                                }
                                super::filter_menu::adjustment_controls(ui, mask);
                            }
                        });
                        ui.collapsing("Glow", |ui| {
                            let mut glow = Filter::CameraRawGlow(w.glow);
                            super::filter_menu::adjustment_controls(ui, &mut glow);
                            if let Filter::CameraRawGlow(values) = glow {
                                w.glow = values;
                            }
                        });
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                        let size = egui::vec2(86.0, 24.0);
                        ok |= ui.add_sized(size, egui::Button::new("OK")).clicked();
                        cancel |= ui.add_sized(size, egui::Button::new("Cancel")).clicked();
                    });
                });
            });
        });
        if ok {
            self.apply_camera_raw(&w.filters());
        } else if !cancel {
            self.camera_raw = Some(w);
        }
    }

    /// Each edit is recorded by Actions on its own; together they are one undo step.
    fn apply_camera_raw(&mut self, filters: &[Filter]) {
        if filters.is_empty() {
            return;
        }
        self.engine.begin_task();
        let done = filters.iter().try_for_each(|&f| self.engine.apply_filter(f));
        self.engine.end_task("Camera Raw");
        match done {
            Ok(()) => self.set_status("Camera Raw applied", false),
            Err(e) => self.set_status(e.to_string(), true),
        }
        self.force_full_upload = true;
    }
}

/// Sets a mask's two points, in percent of the picture, from a drag over it.
fn place(ui: &egui::Ui, response: &egui::Response, placed: Rect, from: &mut Option<Pos2>, v: &mut [i16; 11]) {
    if response.is_pointer_button_down_on() && from.is_none() {
        *from = ui.input(|i| i.pointer.press_origin());
    }
    let Some(start) = *from else { return };
    if let Some(end) = response.interact_pointer_pos() {
        let percent = |p: Pos2| {
            let p = (p - placed.min) / placed.size() * 100.0;
            [p.x, p.y].map(|n| n.round().clamp(0.0, 100.0) as i16)
        };
        let ([mut x0, mut y0], [mut x1, mut y1]) = (percent(start), percent(end));
        let sized = if v[0] == 0 { (x0, y0) != (x1, y1) } else { x0 != x1 && y0 != y1 };
        if sized {
            // A radial mask is the box between the points, whichever way it was dragged.
            if v[0] == 1 {
                (x0, x1, y0, y1) = (x0.min(x1), x0.max(x1), y0.min(y1), y0.max(y1));
            }
            v[1..5].copy_from_slice(&[x0, y0, x1, y1]);
        }
    }
    if !response.is_pointer_button_down_on() {
        *from = None;
    }
}

/// The mask's line or ellipse over the picture, in white on black to show on any tone.
fn outline(painter: &egui::Painter, placed: Rect, v: &[i16; 11]) {
    let at = |x: i16, y: i16| placed.min + placed.size() * Vec2::new(f32::from(x), f32::from(y)) / 100.0;
    let (a, b) = (at(v[1], v[2]), at(v[3], v[4]));
    let points: Vec<Pos2> = if v[0] == 0 {
        vec![a, b]
    } else {
        let (middle, radius) = (a + (b - a) / 2.0, (b - a) / 2.0);
        (0..=64).map(|i| i as f32 / 64.0 * std::f32::consts::TAU).map(|t| middle + Vec2::new(radius.x * t.cos(), radius.y * t.sin())).collect()
    };
    for (width, color) in [(3.0_f32, Color32::BLACK), (1.0, Color32::WHITE)] {
        painter.add(egui::Shape::line(points.clone(), egui::Stroke::new(width, color)));
    }
    for end in [a, b] {
        painter.circle(end, 5.0, Color32::WHITE, egui::Stroke::new(1.0_f32, Color32::BLACK));
    }
}
