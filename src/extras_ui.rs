//! Brush presets, the Perspective Crop tool and the Camera Raw histogram.
use eframe::egui::{self, Color32, Pos2, Stroke, Vec2};

use super::{PhotoRustApp, ToolKind};
use crate::perspective::project;

/// Name, size in pixels, hardness, square tip.
pub(super) const BRUSHES: [(&str, f32, f32, bool); 8] = [
    ("Soft Round", 30.0, 0.05, false),
    ("Hard Round", 30.0, 1.0, false),
    ("Soft Large", 200.0, 0.05, false),
    ("Hard Large", 100.0, 1.0, false),
    ("Detail", 3.0, 1.0, false),
    ("Small Soft", 10.0, 0.3, false),
    ("Square", 30.0, 1.0, true),
    ("Block", 80.0, 1.0, true),
];

impl PhotoRustApp {
    pub(super) fn apply_brush_preset(&mut self, index: usize) {
        if let Some(&(_, size, hardness, square)) = BRUSHES.get(index) {
            (self.brush_size, self.brush_hardness, self.brush_square) = (size, hardness, square);
        }
    }

    pub(super) fn brush_picker(&mut self, ui: &mut egui::Ui) {
        ui.menu_button("Presets \u{23f7}", |ui| {
            ui.set_width(220.0);
            ui.checkbox(&mut self.brush_square, "Square tip");
            ui.separator();
            for (i, &(name, size, hardness, square)) in BRUSHES.iter().enumerate() {
                ui.horizontal(|ui| {
                    // The tip: its shape, and a halo when it is soft.
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(20.0), egui::Sense::hover());
                    let half = (size.sqrt()).clamp(2.0, 9.0);
                    let p = ui.painter();
                    if square {
                        p.rect_filled(egui::Rect::from_center_size(r.center(), Vec2::splat(half * 2.0)), 0.0, Color32::WHITE);
                    } else {
                        if hardness < 0.5 {
                            p.circle_filled(r.center(), half, Color32::from_white_alpha(50));
                        }
                        p.circle_filled(r.center(), if hardness < 0.5 { half * 0.5 } else { half }, Color32::WHITE);
                    }
                    if ui.button(format!("{name}  {size:.0} px")).clicked() {
                        self.apply_brush_preset(i);
                        ui.close_menu();
                    }
                });
            }
        });
    }

    /// Click the four corners clockwise from the top left; drag one to move it.
    pub(super) fn handle_perspective(&mut self, response: &egui::Response, painter: &egui::Painter, to_canvas: &dyn Fn(Pos2) -> Pos2, to_screen: &dyn Fn(Pos2) -> Pos2) {
        let at = response.interact_pointer_pos().map(to_canvas);
        let corners = &mut self.perspective;
        if let Some(p) = at {
            if response.clicked() && corners.len() < 4 {
                corners.push((p.x, p.y));
            } else if response.dragged() {
                let far = |c: &(f32, f32)| (c.0 - p.x).hypot(c.1 - p.y);
                if let Some(nearest) = corners.iter_mut().min_by(|a, b| far(a).total_cmp(&far(b))) {
                    *nearest = (p.x, p.y);
                }
            }
        }
        let screen = |p: (f32, f32)| to_screen(Pos2::new(p.0, p.1));
        let line = Stroke::new(1.0_f32, Color32::from_rgb(80, 160, 255));
        for &c in corners.iter() {
            painter.circle_filled(screen(c), 4.0, Color32::WHITE);
        }
        for pair in corners.windows(2) {
            painter.line_segment([screen(pair[0]), screen(pair[1])], line);
        }
        if let Ok(quad) = <[(f32, f32); 4]>::try_from(corners.as_slice()) {
            painter.line_segment([screen(quad[3]), screen(quad[0])], line);
            for t in [1.0 / 3.0, 2.0 / 3.0] {
                painter.line_segment([screen(project(&quad, t, 0.0)), screen(project(&quad, t, 1.0))], line);
                painter.line_segment([screen(project(&quad, 0.0, t)), screen(project(&quad, 1.0, t))], line);
            }
        }
    }

    pub(super) fn apply_perspective(&mut self) {
        let Ok(corners) = <[(f32, f32); 4]>::try_from(self.perspective.as_slice()) else {
            self.set_status("Click all four corners first", true);
            return;
        };
        match self.engine.perspective_crop(corners) {
            Ok(()) => {
                self.perspective.clear();
                self.force_full_upload = true;
                self.select_tool(ToolKind::Move);
            }
            Err(e) => self.set_status(e.to_string(), true),
        }
    }
}

/// Red, green and blue histograms drawn over one another.
/// The layer's color at a canvas position, if it has a visible pixel there.
pub(super) fn readout(layer: &crate::canvas::Layer, x: i32, y: i32) -> Option<[u8; 3]> {
    let (x, y) = (u32::try_from(x - layer.x).ok()?, u32::try_from(y - layer.y).ok()?);
    if x >= layer.width || y >= layer.height {
        return None;
    }
    let [r, g, b, a] = layer.get_pixel(x, y);
    (a > 0).then_some([r, g, b])
}

pub(super) fn rgb_histogram(ui: &mut egui::Ui, pixels: &[u8], size: Vec2) {
    let mut bins = [[0u32; 256]; 3];
    // A large picture is sampled, to keep the dialog quick.
    let step = (pixels.len() / 4 / 100_000).max(1);
    for p in pixels.as_chunks::<4>().0.iter().step_by(step).filter(|p| p[3] > 0) {
        for c in 0..3 {
            bins[c][usize::from(p[c])] += 1;
        }
    }
    let (r, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    ui.painter().rect_filled(r, 0.0, Color32::from_gray(35));
    let top = bins.iter().flatten().copied().max().unwrap_or(1).max(1) as f32;
    for (channel, color) in bins.iter().zip([Color32::from_rgb(230, 80, 80), Color32::from_rgb(80, 200, 80), Color32::from_rgb(90, 130, 240)]) {
        let points = channel.iter().enumerate().map(|(x, &n)| Pos2::new(r.left() + x as f32 / 255.0 * r.width(), r.bottom() - (n as f32 / top).sqrt() * r.height())).collect();
        ui.painter().add(egui::Shape::line(points, Stroke::new(1.0_f32, color)));
    }
}
