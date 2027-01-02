//! On-screen side of masks and adjustment layers: painting a mask and the Properties sliders.
use eframe::egui::{self, Pos2};

use super::PhotoRustApp;
use crate::canvas::{DirtyRect, Layer};
use crate::filters::{CURVE_INPUTS, Filter};

/// The adjustments offered at the foot of the Layers panel.
pub(super) const ADJUSTMENTS: [Filter; 14] = [
    Filter::Light(0, 0, 0, 0, 0, 0),
    Filter::GradientMap([0, 0, 0], [255, 255, 255]),
    Filter::Grain(25, 25, 50),
    Filter::BrightnessContrast(0, 0),
    Filter::Exposure(0),
    Filter::ColorBalance(0, 0, 0),
    Filter::BLACK_WHITE,
    Filter::PHOTO_FILTER,
    Filter::Vibrance(0, 0, 0, 0),
    Filter::Levels(0, 100, 255),
    Filter::Curves(CURVE_INPUTS),
    Filter::HueSaturation(0, 0, 0),
    Filter::Invert,
    Filter::Desaturate,
];

impl PhotoRustApp {
    /// Whether painting goes to the active layer's mask.
    pub(super) fn mask_target(&self) -> bool {
        self.engine.active.as_ref().and_then(|a| a.current_layer()).is_some_and(|l| {
            l.mask.is_some() && (l.adjustment.is_some() || self.mask_edit.as_deref() == Some(l.id.as_str()))
        })
    }

    /// Brush paints the foreground's gray into the mask, Eraser the background's.
    pub(super) fn paint_mask_input(&mut self, response: &egui::Response, pointer: Option<Pos2>) {
        let primary = egui::PointerButton::Primary;
        let starts = response.drag_started_by(primary) || response.clicked_by(primary);
        if let Some(at) = pointer
            && (starts || (response.dragged_by(primary) && self.is_painting))
        {
            if starts {
                self.engine.push_undo_snapshot("Paint Mask");
                self.is_painting = true;
                self.last_paint_pos = None;
            }
            let from = self.last_paint_pos.unwrap_or(at);
            self.paint_mask(from, at);
            self.last_paint_pos = Some(at);
        }
        if response.drag_stopped() || response.clicked_by(primary) {
            self.is_painting = false;
            self.last_paint_pos = None;
        }
    }

    fn paint_mask(&mut self, from: Pos2, to: Pos2) {
        let color = if self.tool == crate::canvas::ToolKind::Eraser { self.bg_color } else { self.fg_color };
        let gray = ((u32::from(color[0]) * 299 + u32::from(color[1]) * 587 + u32::from(color[2]) * 114 + 500) / 1000) as u8;
        let radius = self.brush_size * 0.5;
        let (opacity, hardness) = (self.brush_opacity, self.brush_hardness);
        let Some(active) = self.engine.active.as_mut() else { return };
        let (cw, ch) = (active.meta.width as f32, active.meta.height as f32);
        let x0 = (from.x.min(to.x) - radius - 1.0).clamp(0.0, cw) as i32;
        let y0 = (from.y.min(to.y) - radius - 1.0).clamp(0.0, ch) as i32;
        let x1 = (from.x.max(to.x) + radius + 2.0).clamp(0.0, cw) as i32;
        let y1 = (from.y.max(to.y) + radius + 2.0).clamp(0.0, ch) as i32;
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let selection = active.selection.clone();
        let Some(mask) = active.current_layer_mut().and_then(|l| l.mask.as_mut()) else { return };
        // The brush engine paints pictures, so lend it the touched patch of the mask as gray.
        let mut patch = Layer::new_transparent(String::new(), String::new(), (x1 - x0) as u32, (y1 - y0) as u32);
        for (i, px) in patch.pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let v = mask.value(x0 + i as i32 % (x1 - x0), y0 + i as i32 / (x1 - x0));
            *px = [v, v, v, 255];
        }
        patch.draw_stroke(
            from.x - x0 as f32, from.y - y0 as f32, to.x - x0 as f32, to.y - y0 as f32,
            radius, [gray, gray, gray, 255], opacity, hardness, false,
        );
        for (i, px) in patch.pixels.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (x0 + i as i32 % (x1 - x0), y0 + i as i32 / (x1 - x0));
            if selection.as_ref().is_none_or(|s| s.contains(x, y)) {
                mask.set(x, y, px[0]);
            }
        }
        active.mark_dirty_rect(DirtyRect { x0: x0 as u32, y0: y0 as u32, x1: x1 as u32 - 1, y1: y1 as u32 - 1 });
    }

    /// Sets temperature and tint so that the color clicked below turns neutral.
    pub(super) fn pick_white_balance(&mut self, at: Pos2) {
        let Some(active) = self.engine.active.as_mut() else { return };
        let (w, h) = (active.meta.width, active.meta.height);
        if at.x < 0.0 || at.y < 0.0 || at.x >= w as f32 || at.y >= h as f32 {
            return;
        }
        let Some(Filter::Vibrance(_, _, vibrance, saturation)) = active.current_layer().and_then(|l| l.adjustment) else {
            return;
        };
        let below = crate::canvas::composite_layers(w, h, &active.layers[..active.active_layer]);
        let i = (at.y as usize * w as usize + at.x as usize) * 4;
        let [r, g, b] = [0, 1, 2].map(|c| f32::from(below[i + c]));
        // The inverse of the shifts in `Filter::Vibrance`.
        let slider = |shift: f32| (shift / 0.4).round().clamp(-100.0, 100.0) as i16;
        let filter = Filter::Vibrance(slider((b - r) / 2.0), slider((g - (r + b) / 2.0) * 2.0 / 3.0), vibrance, saturation);
        self.engine.push_undo_snapshot("White Balance");
        if let Some(active) = self.engine.active.as_mut()
            && let Some(layer) = active.current_layer_mut()
        {
            layer.adjustment = Some(filter);
            active.mark_dirty();
        }
        self.picking_white_balance = false;
        self.force_full_upload = true;
    }

    /// Density, feather and invert for the active layer's mask.
    pub(super) fn mask_properties(&mut self, ui: &mut egui::Ui) {
        let Some(mask) = self.engine.active.as_ref().and_then(|a| a.current_layer()).and_then(|l| l.mask.as_ref()) else {
            return;
        };
        let (mut density, mut feather) = (mask.density, mask.feather());
        ui.strong("Layer Mask");
        let d = ui.add(egui::Slider::new(&mut density, 0..=100).suffix("%").text("Density"));
        let f = ui.add(egui::Slider::new(&mut feather, 0.0..=100.0).suffix(" px").logarithmic(true).text("Feather"));
        let started = [&d, &f].iter().any(|r| r.drag_started() || (r.changed() && !r.dragged()));
        if started {
            self.engine.push_undo_snapshot("Mask Properties");
        }
        if (d.changed() || f.changed())
            && let Some(active) = self.engine.active.as_mut()
            && let Some(mask) = active.current_layer_mut().and_then(|l| l.mask.as_mut())
        {
            mask.density = density;
            mask.set_feather(feather);
            active.mark_dirty();
            self.force_full_upload = true;
        }
        if ui.button("Invert Mask").clicked() {
            let done = self.engine.invert_mask();
            if let Err(e) = done {
                self.set_status(e.to_string(), true);
            }
            self.force_full_upload = true;
        }
        ui.horizontal(|ui| {
            if ui.button("Select and Mask...").clicked() {
                self.open_refine(false, true);
            }
            if ui.button("Color Range...").clicked() {
                self.open_refine(true, true);
            }
        });
        ui.separator();
    }

    /// Properties of an adjustment layer. Returns false for other layers.
    pub(super) fn adjustment_properties(&mut self, ui: &mut egui::Ui) -> bool {
        let Some(mut filter) = self.engine.active.as_ref().and_then(|a| a.current_layer()).and_then(|l| l.adjustment) else {
            return false;
        };
        ui.strong(filter.label());
        let before = filter;
        let mut started = false;
        let mut slider = |ui: &mut egui::Ui, slider: egui::Slider<'_>| {
            let response = ui.add(slider);
            started |= response.drag_started() || (response.changed() && !response.dragged());
        };
        match &mut filter {
            Filter::Levels(black, gamma, white) => {
                slider(ui, egui::Slider::new(black, 0..=253).text("Black"));
                slider(ui, egui::Slider::new(gamma, 10..=999).text("Gamma ×100"));
                slider(ui, egui::Slider::new(white, 2..=255).text("White"));
            }
            Filter::Curves(points) => {
                for (input, point) in CURVE_INPUTS.iter().zip(points) {
                    slider(ui, egui::Slider::new(point, 0..=255).text(format!("at {input}")));
                }
            }
            Filter::HueSaturation(hue, saturation, lightness) => {
                slider(ui, egui::Slider::new(hue, -180..=180).text("Hue"));
                slider(ui, egui::Slider::new(saturation, -100..=100).text("Saturation"));
                slider(ui, egui::Slider::new(lightness, -100..=100).text("Lightness"));
            }
            Filter::GradientMap(from, to) => {
                if ui.button("Reverse").clicked() {
                    std::mem::swap(from, to);
                    started = true;
                }
            }
            Filter::BlackWhiteMix(_) | Filter::BlackWhiteTint(..) | Filter::PhotoFilterColor(..) | Filter::GradientFill(..) | Filter::GradientRamp(_) => {
                started |= crate::gui::adjust_controls::controls(ui, &mut filter);
            }
            other => {
                for (name, value, low, high) in other.fields() {
                    slider(ui, egui::Slider::new(value, low..=high).text(name));
                }
            }
        }
        if matches!(filter, Filter::Vibrance(..)) && ui.selectable_label(self.picking_white_balance, "White balance").clicked() {
            self.picking_white_balance = !self.picking_white_balance;
        }
        // One undo step per drag, not one per frame.
        if started {
            self.engine.push_undo_snapshot("Modify Adjustment");
        }
        if filter != before
            && let Some(active) = self.engine.active.as_mut()
            && let Some(layer) = active.current_layer_mut()
        {
            layer.adjustment = Some(filter);
            active.mark_dirty();
            self.force_full_upload = true;
        }
        true
    }
}
