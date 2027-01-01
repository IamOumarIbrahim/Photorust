//! Canvas handling for Clone Stamp, Remove and Type.
use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};

use super::PhotoRustApp;
use crate::canvas::{Layer, ToolKind};
use crate::retouch;

#[derive(Default)]
pub(super) struct Retouch {
    /// Clone source picked with Alt+click, in canvas pixels.
    source: Option<Pos2>,
    /// Offset from the brush to the source, and the layer as it was when the stroke began.
    stroke: Option<((i32, i32), Layer)>,
    /// Points painted with Remove, in canvas pixels.
    marks: Vec<Pos2>,
    /// Text being typed and where it goes.
    text: Option<(Pos2, String)>,
    size: f32,
}

impl Retouch {
    pub(super) fn has_dialog(&self) -> bool {
        self.text.is_some()
    }
}

impl PhotoRustApp {
    pub(super) fn handle_retouch(&mut self, response: &egui::Response, painter: &egui::Painter, canvas: Rect, to_canvas: &dyn Fn(Pos2) -> Pos2) {
        let at = response.interact_pointer_pos().map(|p| to_canvas(p));
        let primary = egui::PointerButton::Primary;
        let began = response.drag_started_by(primary) || response.clicked_by(primary);
        let moving = response.dragged_by(primary) || began;
        let ended = response.drag_stopped() || response.clicked_by(primary);
        let radius = self.brush_size * 0.5;
        match self.tool {
            ToolKind::Type => {
                if let (true, Some(p)) = (response.clicked_by(primary), at) {
                    self.retouch.text = Some((p, String::new()));
                }
            }
            ToolKind::Remove => {
                if began {
                    self.retouch.marks.clear();
                }
                if let (true, Some(p)) = (moving, at) {
                    self.retouch.marks.push(p);
                }
                for p in &self.retouch.marks {
                    let tint = Color32::from_rgba_unmultiplied(255, 40, 90, 40);
                    painter.circle_filled(canvas.min + p.to_vec2() * self.zoom, radius * self.zoom, tint);
                }
                if ended {
                    self.finish_remove(radius);
                }
            }
            _ => {
                let alt = response.ctx.input(|i| i.modifiers.alt);
                if let Some(source) = self.retouch.source {
                    let shown = self.retouch.stroke.as_ref().zip(at).map_or(source, |((o, _), p)| p + Vec2::new(o.0 as f32, o.1 as f32));
                    let c = canvas.min + shown.to_vec2() * self.zoom;
                    let pen = Stroke::new(1.0_f32, Color32::WHITE);
                    painter.line_segment([c - Vec2::new(6.0, 0.0), c + Vec2::new(6.0, 0.0)], pen);
                    painter.line_segment([c - Vec2::new(0.0, 6.0), c + Vec2::new(0.0, 6.0)], pen);
                }
                let Some(p) = at else {
                    return;
                };
                if alt && response.clicked_by(primary) {
                    self.retouch.source = Some(p);
                    self.set_status("Clone source set", false);
                    return;
                }
                if began && !alt {
                    let Some(source) = self.retouch.source else {
                        self.set_status("Alt+click to choose what to clone first", true);
                        return;
                    };
                    let start = response.ctx.input(|i| i.pointer.press_origin()).map_or(p, |s| to_canvas(s));
                    self.engine.push_undo_snapshot();
                    let offset = source - start;
                    self.retouch.stroke = self
                        .engine
                        .active
                        .as_ref()
                        .and_then(|a| a.current_layer())
                        .map(|layer| ((offset.x.round() as i32, offset.y.round() as i32), layer.clone()));
                }
                if let (true, Some((offset, before))) = (moving, &self.retouch.stroke)
                    && let Some(active) = self.engine.active.as_mut()
                    && let Some(layer) = active.current_layer_mut()
                {
                    let centre = (p.x - layer.x as f32, p.y - layer.y as f32);
                    retouch::clone_dab(layer, before, centre, *offset, radius, self.brush_hardness);
                    active.clip_to_selection(None);
                    active.mark_dirty();
                    self.force_full_upload = true;
                }
                if ended {
                    self.retouch.stroke = None;
                }
            }
        }
    }

    fn finish_remove(&mut self, radius: f32) {
        let marks = std::mem::take(&mut self.retouch.marks);
        if marks.is_empty() {
            return;
        }
        self.engine.push_undo_snapshot();
        if let Some(active) = self.engine.active.as_mut()
            && let Some(layer) = active.current_layer_mut()
        {
            let (w, h) = (layer.width as usize, layer.height as usize);
            let mut hole = vec![false; w * h];
            for m in marks {
                let (cx, cy) = (m.x - layer.x as f32, m.y - layer.y as f32);
                for y in (cy - radius).max(0.0) as usize..((cy + radius).ceil().max(0.0) as usize).min(h) {
                    for x in (cx - radius).max(0.0) as usize..((cx + radius).ceil().max(0.0) as usize).min(w) {
                        hole[y * w + x] |= (x as f32 + 0.5 - cx).hypot(y as f32 + 0.5 - cy) <= radius;
                    }
                }
            }
            retouch::remove(layer, &hole);
            active.clip_to_selection(None);
            active.mark_dirty();
            self.force_full_upload = true;
        }
    }

    pub(super) fn retouch_options(&mut self, ui: &mut egui::Ui) {
        if self.tool == ToolKind::Type {
            if self.retouch.size == 0.0 {
                self.retouch.size = 48.0;
            }
            ui.label("Source Sans 3   Regular");
            ui.add(egui::DragValue::new(&mut self.retouch.size).range(6.0..=600.0).suffix(" px"));
            ui.label("Click the picture to add text");
            return;
        }
        ui.label("Size");
        ui.add(egui::Slider::new(&mut self.brush_size, 1.0..=500.0).logarithmic(true));
        ui.label(if self.tool == ToolKind::Remove { "Paint over the object" } else { "Alt+click sets the source" });
    }

    pub(super) fn render_text_dialog(&mut self, ctx: &egui::Context) {
        let Some((at, mut text)) = self.retouch.text.take() else {
            return;
        };
        let (mut ok, mut cancel) = ctx.input(|i| (i.modifiers.command && i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
        egui::Modal::new(egui::Id::new("type_text")).show(ctx, |ui| {
            ui.strong("Type");
            ui.add(egui::TextEdit::multiline(&mut text).desired_width(320.0).hint_text("Your text")).request_focus();
            ui.horizontal(|ui| {
                ok |= ui.button("OK (Ctrl+Enter)").clicked();
                cancel |= ui.button("Cancel").clicked();
            });
        });
        if ok && !text.trim().is_empty() {
            let name: String = text.lines().next().unwrap_or_default().chars().take(30).collect();
            let size = if self.retouch.size == 0.0 { 48.0 } else { self.retouch.size };
            match self.engine.add_layer(Some(name)) {
                Ok(_) => {
                    if let Some(active) = self.engine.active.as_mut()
                        && let Some(layer) = active.current_layer_mut()
                    {
                        retouch::draw_text(layer, &text, size, self.fg_color, (at.x, at.y));
                        active.mark_dirty();
                        self.force_full_upload = true;
                    }
                }
                Err(e) => self.set_status(e.to_string(), true),
            }
        } else if !ok && !cancel {
            self.retouch.text = Some((at, text));
        }
    }

    /// Selects what differs from the colors around the edge; `cut` also clears the rest.
    pub(super) fn select_subject(&mut self, cut: bool) {
        let found = self.engine.active.as_ref().and_then(|a| {
            let size = (a.meta.width as usize, a.meta.height as usize);
            a.current_layer().and_then(|l| crate::selection::subject(l, 40, size))
        });
        let Some(subject) = found else {
            self.set_status("No subject stands out from the background", true);
            return;
        };
        if let Some(a) = self.engine.active.as_mut() {
            a.selection = Some(subject.clone());
        }
        if cut {
            let mut rest = subject.clone();
            rest.inverted = true;
            if let Some(a) = self.engine.active.as_mut() {
                a.selection = Some(rest);
            }
            let result = self.engine.clear_active_layer();
            if let Some(a) = self.engine.active.as_mut() {
                a.selection = Some(subject);
            }
            match result {
                Ok(()) => self.force_full_upload = true,
                Err(e) => self.set_status(e.to_string(), true),
            }
        }
    }
}
