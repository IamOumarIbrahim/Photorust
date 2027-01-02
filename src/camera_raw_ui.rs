//! Filter > Camera Raw: a large preview beside every Camera Raw control.
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Vec2};

use super::PhotoRustApp;
use crate::brush_mask::{BrushMask, Stroke};
use crate::canvas::Layer;
use crate::filters::Filter;

/// The longest side of the preview, in pixels.
const PREVIEW: u32 = 1200;
/// How near a press must be to a dot to take hold of it, in screen points.
const GRAB: f32 = 12.0;
const GLOW_OFF: [i16; 6] = [0, 30, 50, 0, 0, 0];
/// Amount, size and roughness.
const GRAIN_OFF: [i16; 3] = [0, 25, 50];
/// New masks: placed, but with every adjustment at zero.
pub(super) const GRADIENT: Filter = Filter::CameraRawMask([0, 50, 0, 50, 100, 50, 0, 0, 0, 0, 0]);
/// Starts on mid gray until a color is picked from the picture.
pub(super) const COLOR: Filter = Filter::CameraRawColor([128, 128, 128, 30, 0, 0, 0, 0, 0]);
const RANGE: Filter = Filter::CameraRawRange([70, 100, 20, 0, 0, 0, 0, 0]);

#[derive(Clone, PartialEq)]
enum Edit {
    Filter(Filter),
    Brush(BrushMask),
}

pub(super) struct Workspace {
    /// The layer, shrunk for the preview.
    source: Layer,
    pub(super) basic: [i16; 12],
    pub(super) curve: [i16; 4],
    pub(super) mixer: [[i16; 3]; 8],
    pub(super) glow: [i16; 6],
    pub(super) grain: [i16; 3],
    /// Gradient and range masks, each with its own adjustments, applied in order.
    pub(super) masks: Vec<Filter>,
    /// The mask being edited.
    pub(super) current: usize,
    /// Where the preview picture was drawn.
    pub(super) placed: Rect,
    /// Magnification over the fitted size, and how far the picture is moved.
    zoom: f32,
    pan: Vec2,
    pub(super) brush: BrushMask,
    /// Dragging on the preview paints the brush mask.
    pub(super) painting: bool,
    erasing: bool,
    brush_size: f32,
    /// A stroke is being drawn.
    stroking: bool,
    /// The fixed end of a drag on the preview, and whether the start is moving.
    drag: Option<(Pos2, bool)>,
    /// Show the layer as it was.
    before: bool,
    shown: Option<(Vec<Edit>, Layer, egui::TextureHandle)>,
}

impl Workspace {
    /// The edits that change something, in the order they are applied.
    fn edits(&self) -> Vec<Edit> {
        let mut out = Vec::new();
        if self.basic != [0; 12] {
            out.push(Filter::CameraRaw(self.basic));
        }
        if self.curve != [0; 4] || self.mixer != [[0; 3]; 8] {
            out.push(Filter::CameraRawMix(self.curve, self.mixer));
        }
        for &mask in &self.masks {
            match mask {
                m @ Filter::CameraRawMask([shape, x0, y0, x1, y1, .., e, c, t, sat]) => {
                    let sized = if shape == 0 { (x0, y0) != (x1, y1) } else { x0 != x1 && y0 != y1 };
                    if sized && [e, c, t, sat] != [0; 4] {
                        out.push(m);
                    }
                }
                m @ (Filter::CameraRawRange([.., e, c, t, sat]) | Filter::CameraRawColor([.., e, c, t, sat])) if [e, c, t, sat] != [0; 4] => out.push(m),
                _ => {}
            }
        }
        let mut out: Vec<Edit> = out.into_iter().map(Edit::Filter).collect();
        if self.brush.changes() {
            out.push(Edit::Brush(self.brush.clone()));
        }
        if self.glow[0] > 0 {
            out.push(Edit::Filter(Filter::CameraRawGlow(self.glow)));
        }
        // Last, so that nothing else smooths or brightens the grain.
        let [amount, size, roughness] = self.grain;
        if amount > 0 {
            out.push(Edit::Filter(Filter::Grain(amount, size, roughness)));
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
        self.camera_raw = Some(Workspace { source, basic: [0; 12], curve: [0; 4], mixer: [[0; 3]; 8], glow: GLOW_OFF, grain: GRAIN_OFF, masks: Vec::new(), current: 0, placed: Rect::NOTHING, zoom: 1.0, pan: Vec2::ZERO, drag: None, before: false, shown: None, brush: BrushMask::default(), painting: false, erasing: false, brush_size: 10.0, stroking: false });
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
            let wanted = if w.before { Vec::new() } else { w.edits() };
            if w.shown.as_ref().is_none_or(|(made, ..)| *made != wanted && !ctx.input(|i| i.pointer.any_down())) {
                let mut picture = w.source.clone();
                for edit in &wanted {
                    match edit {
                        Edit::Filter(filter) => filter.apply(&mut picture),
                        Edit::Brush(mask) => mask.apply(&mut picture),
                    }
                }
                let image = egui::ColorImage::from_rgba_unmultiplied([picture.width as usize, picture.height as usize], &picture.pixels);
                let texture = ui.ctx().load_texture("camera-raw", image, egui::TextureOptions::LINEAR);
                w.shown = Some((wanted, picture, texture));
                ui.ctx().request_repaint();
            }
            // Held aside while the controls change the workspace.
            let Some(shown) = w.shown.take() else { return };
            let (_, picture, texture) = &shown;
            let height = (room.y - 60.0).max(200.0);
            ui.horizontal_top(|ui| {
                let (area, response) = ui.allocate_exact_size(Vec2::new((room.x - 340.0).max(100.0), height), Sense::click_and_drag());
                let size = Vec2::new(picture.width as f32, picture.height as f32);
                let zoom = (area.width() / size.x).min(area.height() / size.y) * w.zoom;
                // Scrolling over a zoomed picture moves it, but not past its edges.
                if response.hovered() {
                    w.pan += ui.input(|i| i.smooth_scroll_delta);
                }
                let spare = ((size * zoom - area.size()) / 2.0).max(Vec2::ZERO);
                w.pan = w.pan.clamp(-spare, spare);
                let placed = Rect::from_center_size(area.center() + w.pan, size * zoom);
                ui.painter().rect_filled(area, 0.0, Color32::from_gray(30));
                ui.painter_at(area).image(texture.id(), placed, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                w.placed = placed;
                if w.painting {
                    w.paint(&response, placed);
                    w.show_strokes(&ui.painter_at(area), placed);
                } else if let Some(Filter::CameraRawMask(v)) = w.masks.get_mut(w.current) {
                    place(ui, &response, placed, &mut w.drag, v);
                    outline(&ui.painter_at(area), placed, v);
                } else if let Some(Filter::CameraRawColor(v)) = w.masks.get_mut(w.current)
                    && response.clicked()
                    && let Some(at) = response.interact_pointer_pos().filter(|p| placed.contains(*p))
                {
                    // From the layer as it was, not the adjusted preview.
                    let p = (at - placed.min) / zoom;
                    if let Some(rgb) = super::extras_ui::readout(&w.source, w.source.x + p.x as i32, w.source.y + p.y as i32) {
                        v[..3].copy_from_slice(&rgb.map(i16::from));
                    }
                }
                let under = response.hover_pos().filter(|p| placed.contains(*p) && area.contains(*p)).and_then(|p| {
                    let p = (p - placed.min) / zoom;
                    super::extras_ui::readout(picture, picture.x + p.x as i32, picture.y + p.y as i32)
                });
                ui.vertical(|ui| {
                    ui.set_width(320.0);
                    super::extras_ui::rgb_histogram(ui, &picture.pixels, Vec2::new(ui.available_width(), 120.0));
                    ui.label(under.map_or_else(|| "R \u{2013}  G \u{2013}  B \u{2013}".to_string(), |[r, g, b]| format!("R {r}  G {g}  B {b}")));
                    ui.checkbox(&mut w.before, "Show original");
                    ui.horizontal(|ui| {
                        ui.label("Zoom");
                        for (name, level) in [("Fit", 1.0), ("2\u{d7}", 2.0), ("4\u{d7}", 4.0)] {
                            ui.selectable_value(&mut w.zoom, level, name);
                        }
                    })
                    .response
                    .on_hover_text("Scroll over the picture to move it");
                    if selected {
                        ui.label("OK changes only the selection.");
                    }
                    ui.separator();
                    egui::ScrollArea::vertical().max_height((height - 284.0).max(80.0)).auto_shrink([false, false]).show(ui, |ui| {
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
                                for (name, new) in [("Add Gradient", GRADIENT), ("Add Range", RANGE), ("Add Color", COLOR)] {
                                    if ui.button(name).clicked() {
                                        w.masks.push(new);
                                        w.current = w.masks.len() - 1;
                                    }
                                }
                            });
                            ui.horizontal_wrapped(|ui| {
                                for (i, mask) in w.masks.iter().enumerate() {
                                    let kind = match mask {
                                        Filter::CameraRawRange(_) => "Range",
                                        Filter::CameraRawColor(_) => "Color",
                                        _ => "Gradient",
                                    };
                                    ui.selectable_value(&mut w.current, i, format!("{} {kind}", i + 1));
                                }
                            });
                            if let Some(mask) = w.masks.get_mut(w.current) {
                                if matches!(mask, Filter::CameraRawMask(_)) {
                                    ui.label("Drag a dot to move it, or elsewhere to redraw.");
                                }
                                if matches!(mask, Filter::CameraRawColor(_)) {
                                    ui.label("Click the picture to pick a color.");
                                }
                                super::filter_menu::adjustment_controls(ui, mask);
                                if ui.button("Delete Mask").clicked() {
                                    w.masks.remove(w.current);
                                    w.current = w.current.min(w.masks.len().saturating_sub(1));
                                }
                            }
                        });
                        ui.collapsing("Brush", |ui| {
                            ui.checkbox(&mut w.painting, "Paint on the picture");
                            ui.checkbox(&mut w.erasing, "Erase");
                            ui.horizontal(|ui| {
                                ui.label("Size");
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.add(egui::DragValue::new(&mut w.brush_size).range(1.0..=100.0).max_decimals(0).suffix("%"));
                                });
                            });
                            ui.spacing_mut().slider_width = ui.available_width() - 10.0;
                            ui.add(egui::Slider::new(&mut w.brush_size, 1.0..=100.0).show_value(false));
                            super::filter_menu::raw_slider(ui, "Exposure ×100", &mut w.brush.exposure, -500..=500);
                            for (name, value) in [("Contrast", &mut w.brush.contrast), ("Temperature", &mut w.brush.temperature), ("Saturation", &mut w.brush.saturation)] {
                                super::filter_menu::raw_slider(ui, name, value, -100..=100);
                            }
                            if ui.button("Clear Brush").clicked() {
                                w.brush.strokes.clear();
                            }
                        });
                        ui.collapsing("Grain", |ui| {
                            for (name, value) in ["Amount", "Size", "Roughness"].into_iter().zip(&mut w.grain) {
                                super::filter_menu::raw_slider(ui, name, value, 0..=100);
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
            w.shown = Some(shown);
        });
        if ok {
            self.apply_camera_raw(&w.edits());
        } else if !cancel {
            self.camera_raw = Some(w);
        }
    }

    /// Each edit is recorded by Actions on its own; together they are one undo step.
    fn apply_camera_raw(&mut self, edits: &[Edit]) {
        if edits.is_empty() {
            return;
        }
        self.engine.begin_task();
        let done = edits.iter().try_for_each(|edit| match edit {
            Edit::Filter(f) => self.engine.apply_filter(*f),
            Edit::Brush(mask) => self.engine.brush_adjust(mask),
        });
        self.engine.end_task("Camera Raw");
        match done {
            Ok(()) => self.set_status("Camera Raw applied", false),
            Err(e) => self.set_status(e.to_string(), true),
        }
        self.force_full_upload = true;
    }
}

impl Workspace {
    /// Adds the pointer's path to the brush mask while the button is down.
    fn paint(&mut self, response: &egui::Response, placed: Rect) {
        if !response.is_pointer_button_down_on() && !response.drag_stopped() {
            self.stroking = false;
            return;
        }
        let Some(at) = response.interact_pointer_pos() else { return };
        let p = (at - placed.min) / placed.size() * 100.0;
        let point = (p.x.clamp(0.0, 100.0), p.y.clamp(0.0, 100.0));
        if !self.stroking {
            if !placed.contains(at) {
                return;
            }
            self.brush.strokes.push(Stroke { points: Vec::new(), size: self.brush_size, erase: self.erasing });
            self.stroking = true;
        }
        if let Some(stroke) = self.brush.strokes.last_mut()
            && stroke.points.last() != Some(&point)
        {
            stroke.points.push(point);
        }
        self.stroking = response.is_pointer_button_down_on();
    }

    /// A faint red trace of what was painted; erasing strokes are gray.
    fn show_strokes(&self, painter: &egui::Painter, placed: Rect) {
        for stroke in &self.brush.strokes {
            let width = stroke.size / 100.0 * placed.width().max(placed.height());
            let color = if stroke.erase { Color32::from_rgba_unmultiplied(128, 128, 128, 70) } else { Color32::from_rgba_unmultiplied(255, 40, 40, 70) };
            let points: Vec<Pos2> = stroke.points.iter().map(|p| placed.min + placed.size() * Vec2::new(p.0, p.1) / 100.0).collect();
            if let [only] = points[..] {
                painter.circle_filled(only, width / 2.0, color);
            } else {
                // The line has square ends; add the brush's round ones.
                let n = points.len();
                for (end, next) in [(points[0], points[1]), (points[n - 1], points[n - 2])] {
                    let away = (end - next).angle();
                    let half = (0..=16).map(|i| end + Vec2::angled(away + (i as f32 / 16.0 - 0.5) * std::f32::consts::PI) * (width / 2.0));
                    painter.add(egui::Shape::convex_polygon(half.collect(), color, egui::Stroke::NONE));
                }
                painter.add(egui::Shape::line(points, egui::Stroke::new(width, color)));
            }
        }
    }
}

/// Where a point given in percent of the picture is drawn.
fn screen(placed: Rect, x: i16, y: i16) -> Pos2 {
    placed.min + placed.size() * Vec2::new(f32::from(x), f32::from(y)) / 100.0
}

/// Sets a mask's two points, in percent of the picture, from a drag over it.
fn place(ui: &egui::Ui, response: &egui::Response, placed: Rect, drag: &mut Option<(Pos2, bool)>, v: &mut [i16; 11]) {
    if response.is_pointer_button_down_on() && drag.is_none() {
        *drag = ui.input(|i| i.pointer.press_origin()).map(|press| {
            let (a, b) = (screen(placed, v[1], v[2]), screen(placed, v[3], v[4]));
            if press.distance(a) <= GRAB {
                (b, true)
            } else if press.distance(b) <= GRAB {
                (a, false)
            } else {
                (press, false)
            }
        });
    }
    let Some((fixed, moving_start)) = *drag else { return };
    if let Some(end) = response.interact_pointer_pos() {
        let percent = |p: Pos2| {
            let p = (p - placed.min) / placed.size() * 100.0;
            [p.x, p.y].map(|n| n.round().clamp(0.0, 100.0) as i16)
        };
        let (start, end) = if moving_start { (end, fixed) } else { (fixed, end) };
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
        *drag = None;
    }
}

/// The mask's line or ellipse over the picture, in white on black to show on any tone.
fn outline(painter: &egui::Painter, placed: Rect, v: &[i16; 11]) {
    let (a, b) = (screen(placed, v[1], v[2]), screen(placed, v[3], v[4]));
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
