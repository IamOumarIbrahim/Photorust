//! View > Quick Compare: the picture as it was opened, beside the edit.
use eframe::egui::{self, Color32, Pos2, Rect, Stroke, TextureHandle};

use super::{PhotoRustApp, ToolKind};

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Mode {
    LeftRight,
    TopBottom,
    Single,
}

const MODES: [(Mode, &str); 3] =
    [(Mode::LeftRight, "Left/Right Split View"), (Mode::TopBottom, "Top/Bottom Split View"), (Mode::Single, "Single View (hold to see edit)")];

pub(super) struct Compare {
    pub(super) mode: Mode,
    /// Where the divider is, as a part of the canvas.
    pub(super) split: f32,
    original: TextureHandle,
    size: egui::Vec2,
    document: String,
}

impl PhotoRustApp {
    pub(super) fn start_compare(&mut self, ctx: &egui::Context, mode: Mode) {
        let Some(active) = &self.engine.active else { return };
        let (w, h, pixels) = &active.original;
        let image = egui::ColorImage::from_rgba_unmultiplied([*w as usize, *h as usize], pixels);
        let original = ctx.load_texture("compare_original", image, egui::TextureOptions::LINEAR);
        let size = egui::vec2(*w as f32, *h as f32);
        (self.view_angle, self.view_flip) = (0.0, false);
        self.compare = Some(Compare { mode, split: 0.5, original, size, document: active.meta.id.clone() });
    }

    pub(super) fn compare_menu(&mut self, ui: &mut egui::Ui) {
        ui.menu_button("Quick Compare", |ui| {
            for (mode, label) in MODES {
                if ui.button(label).clicked() {
                    self.start_compare(ui.ctx(), mode);
                    ui.close_menu();
                }
            }
        });
    }

    /// Draws the original over its half and handles the divider. While this
    /// returns `true` the tools are off, so nothing is edited by accident.
    pub(super) fn show_compare(&mut self, response: &egui::Response, painter: &egui::Painter, canvas: Rect, panning: bool) -> bool {
        let same = |c: &Compare| self.engine.active.as_ref().is_some_and(|a| a.meta.id == c.document);
        if !self.compare.as_ref().is_some_and(same) {
            self.compare = None;
        }
        let zoom = self.zoom;
        let hand = panning || self.tool == ToolKind::Hand;
        let Some(c) = &mut self.compare else { return false };
        let held = !hand && response.is_pointer_button_down_on() && response.ctx.input(|i| i.pointer.primary_down());
        if held
            && c.mode != Mode::Single
            && let Some(p) = response.interact_pointer_pos()
        {
            let at = (p - canvas.min) / canvas.size();
            c.split = if c.mode == Mode::LeftRight { at.x } else { at.y }.clamp(0.0, 1.0);
        }
        // The original keeps its own size if the canvas has since changed.
        let place = Rect::from_center_size(canvas.center(), c.size * zoom);
        let across = canvas.min + canvas.size() * c.split;
        let clip = painter.clip_rect();
        let part = match c.mode {
            Mode::LeftRight => Rect::from_min_max(clip.min, Pos2::new(across.x, clip.max.y)),
            Mode::TopBottom => Rect::from_min_max(clip.min, Pos2::new(clip.max.x, across.y)),
            Mode::Single if held => return true,
            Mode::Single => clip,
        };
        let whole = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        painter.with_clip_rect(part).image(c.original.id(), place, whole, Color32::WHITE);
        let line = Stroke::new(2.0_f32, Color32::WHITE);
        let handle = match c.mode {
            Mode::LeftRight => {
                painter.vline(across.x, clip.y_range(), line);
                Some(Pos2::new(across.x, canvas.center().y))
            }
            Mode::TopBottom => {
                painter.hline(clip.x_range(), across.y, line);
                Some(Pos2::new(canvas.center().x, across.y))
            }
            Mode::Single => None,
        };
        if let Some(at) = handle {
            painter.circle(at, 7.0, Color32::WHITE, Stroke::new(1.0_f32, Color32::from_gray(60)));
        }
        true
    }

    /// The floating bar with the view choice and Done; Esc also ends.
    pub(super) fn compare_bar(&mut self, ctx: &egui::Context) {
        let Some(c) = &mut self.compare else { return };
        let mut done = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        egui::Area::new(egui::Id::new("compare_bar")).anchor(egui::Align2::CENTER_BOTTOM, [0.0, -48.0]).show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Compare");
                    let name = MODES.iter().find(|m| m.0 == c.mode).map_or("", |m| m.1);
                    egui::ComboBox::from_id_salt("compare_mode").selected_text(name).show_ui(ui, |ui| {
                        for (mode, label) in MODES {
                            ui.selectable_value(&mut c.mode, mode, label);
                        }
                    });
                    done |= ui.button("Done").clicked();
                });
            });
        });
        if done {
            self.compare = None;
        }
    }
}
