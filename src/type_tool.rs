//! Editing type directly on the canvas, and applying character settings to it.
use super::Turned;
use eframe::egui::{self, Color32, Event, Key, Pos2, Rect, Shape, Stroke};

use super::PhotoRustApp;
use crate::canvas::ToolKind;
use crate::text::{self, CharStyle, TextData};

pub(super) struct Session {
    layer: String,
    caret: usize,
    anchor: usize,
    /// The text when editing began; `None` for a layer made by this session.
    before: Option<TextData>,
    /// Style of the next typed character.
    next: CharStyle,
    /// Foreground color last seen, to recolor the selection when it changes.
    foreground: [u8; 4],
}

impl Session {
    fn range(&self) -> (usize, usize) {
        (self.caret.min(self.anchor), self.caret.max(self.anchor))
    }

    #[cfg(test)]
    pub(super) fn select(&mut self, from: usize, to: usize) {
        (self.anchor, self.caret) = (from, to);
    }
}

/// The style typed text would take after the caret moved to `at`.
fn style_at(data: &TextData, at: usize, fallback: &CharStyle) -> CharStyle {
    data.styles.get(at.saturating_sub(1)).or_else(|| data.styles.first()).unwrap_or(fallback).clone()
}

fn word(data: &TextData, at: usize) -> (usize, usize) {
    let chars: Vec<char> = data.text.chars().collect();
    let inside = |i: usize| chars.get(i).is_some_and(|c| c.is_alphanumeric());
    let start = (0..at).rev().take_while(|&i| inside(i)).last().unwrap_or(at);
    let end = (at..chars.len()).take_while(|&i| inside(i)).last().map_or(at, |i| i + 1);
    (start, end)
}

impl PhotoRustApp {
    /// The floating bar of common actions along the bottom of the picture.
    pub(super) fn action_bar(&mut self, ctx: &egui::Context, viewport: Rect) {
        if !self.layout.show_action_bar || self.screen != super::Screen::Editor || self.editing_shape() || self.tool == ToolKind::Crop || viewport.width() < 420.0 {
            return;
        }
        let home = viewport.center_bottom() - egui::vec2(0.0, 12.0);
        let at = home + egui::Vec2::from(self.layout.action_bar_offset);
        let mut moved = false;
        egui::Area::new(egui::Id::new("action_bar"))
            .order(egui::Order::Middle)
            .pivot(egui::Align2::CENTER_BOTTOM)
            .fixed_pos(at.clamp(viewport.min, viewport.max))
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (grip, response) = ui.allocate_exact_size(egui::vec2(10.0, 18.0), egui::Sense::drag());
                        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Other, true, "Move bar"));
                        for dy in [-4.0, 0.0, 4.0] {
                            ui.painter().hline(grip.x_range(), grip.center().y + dy, ui.visuals().widgets.noninteractive.fg_stroke);
                        }
                        if !self.layout.action_bar_pinned {
                            let response = response.on_hover_cursor(egui::CursorIcon::Grab);
                            if response.dragged() {
                                let to = (at + response.drag_delta()).clamp(viewport.min, viewport.max);
                                self.layout.action_bar_offset = (to - home).into();
                            }
                            moved |= response.drag_stopped();
                        }
                        if self.tool == ToolKind::Type {
                            self.face_toggles(ui);
                            self.size_and_color(ui);
                            moved |= self.action_bar_menu(ui);
                            return;
                        }
                        if ui.button("Select subject").clicked() {
                            self.select_subject(false);
                        }
                        if ui.button("Remove background").clicked() {
                            self.select_subject(true);
                        }
                        ui.menu_button("Adjust colors", |ui| {
                            use crate::filters::Filter;
                            let choices = [
                                Filter::Light(0, 0, 0, 0, 0, 0),
                                Filter::Vibrance(0, 0, 0, 0),
                                Filter::HueSaturation(0, 0, 0),
                                Filter::BLACK_WHITE,
                                Filter::Invert,
                            ];
                            // Each adds an adjustment layer, so the picture itself is kept.
                            for filter in choices {
                                if ui.button(filter.label()).clicked() {
                                    match self.engine.add_adjustment_layer(filter) {
                                        Ok(_) => self.force_full_upload = true,
                                        Err(e) => self.set_status(e.to_string(), true),
                                    }
                                    ui.close_menu();
                                }
                            }
                            ui.separator();
                            if ui.button("All adjustments").clicked() {
                                self.show_panel(super::workspace::Panel::Adjustments);
                                ui.close_menu();
                            }
                        });
                        moved |= self.action_bar_menu(ui);
                    });
                });
            });
        if moved && let Err(e) = self.engine.config_store.save_layout_config(&self.layout) {
            self.set_status(format!("Failed to save layout: {e}"), true);
        }
    }

    /// The "…" menu of the floating bar. Returns whether the layout changed.
    fn action_bar_menu(&mut self, ui: &mut egui::Ui) -> bool {
        let mut changed = false;
        ui.menu_button("…", |ui| {
            if ui.button("Hide bar").clicked() {
                self.layout.show_action_bar = false;
                changed = true;
                ui.close_menu();
            }
            if ui.button("Reset bar position").clicked() {
                self.layout.action_bar_offset = [0.0, 0.0];
                changed = true;
                ui.close_menu();
            }
            if ui.checkbox(&mut self.layout.action_bar_pinned, "Pin bar position").changed() {
                changed = true;
                ui.close_menu();
            }
        });
        changed
    }

    fn session_data(&self) -> Option<&TextData> {
        let id = &self.text_session.as_ref()?.layer;
        self.engine.active.as_ref()?.current_layer().filter(|l| &l.id == id)?.text.as_deref()
    }

    /// Changes the edited (or active) type layer and redraws it.
    fn change_type(&mut self, change: impl FnOnce(&mut TextData)) {
        let Some(active) = self.engine.active.as_mut() else {
            return;
        };
        let (cw, ch) = (active.meta.width, active.meta.height);
        let Some(layer) = active.current_layer_mut() else {
            return;
        };
        let Some(mut data) = layer.text.take() else {
            return;
        };
        change(&mut data);
        data.render(layer, cw, ch);
        layer.text = Some(data);
        active.mark_dirty();
        self.force_full_upload = true;
    }

    /// Ends editing. An empty new layer is removed, and an unchanged one leaves no undo step.
    pub(super) fn finish_type(&mut self) {
        let Some(session) = self.text_session.take() else {
            return;
        };
        let Some(active) = self.engine.active.as_mut() else {
            return;
        };
        let Some(index) = active.layers.iter().position(|l| l.id == session.layer) else {
            return;
        };
        let now = active.layers[index].text.as_deref().cloned();
        if session.before.is_none() {
            match now {
                Some(data) if !data.is_empty() => {
                    active.layers[index].name = data.text.lines().next().unwrap_or("Text").chars().take(30).collect();
                }
                _ => {
                    active.layers.remove(index);
                    active.active_layer = index.saturating_sub(1);
                    active.mark_dirty();
                    self.force_full_upload = true;
                    self.engine.discard_undo_step();
                }
            }
        } else if session.before == now {
            self.engine.discard_undo_step();
        }
    }

    /// The topmost visible type layer under a canvas point, with the caret position there.
    fn type_at(&self, p: Pos2) -> Option<(usize, usize)> {
        let layers = &self.engine.active.as_ref()?.layers;
        layers.iter().enumerate().rev().filter(|(_, l)| l.visible && !l.locked).find_map(|(i, l)| {
            let data = l.text.as_ref()?;
            let local = text::apply(text::invert(data.matrix)?, (p.x, p.y));
            let layout = data.layout(&CharStyle::default());
            let inside = layout.lines.iter().any(|line| {
                local.1 >= line.top && local.1 < line.bottom && local.0 >= layout.x[line.start] - 6.0 && local.0 <= layout.x[line.end] + 6.0
            });
            let inside = inside || data.boxed.is_some_and(|b| (0.0..b[0]).contains(&local.0) && (0.0..b[1]).contains(&local.1));
            inside.then(|| (i, layout.hit(local)))
        })
    }

    fn begin_type(&mut self, p: Pos2) {
        let foreground = self.fg_color;
        if let Some((index, caret)) = self.type_at(p) {
            self.engine.set_active_layer(index);
            self.engine.push_undo_snapshot("Edit Type Layer");
            let Some(layer) = self.engine.active.as_ref().and_then(|a| a.current_layer()) else {
                return;
            };
            let Some(data) = layer.text.as_deref() else {
                return;
            };
            self.text_session = Some(Session {
                layer: layer.id.clone(),
                caret,
                anchor: caret,
                before: Some(data.clone()),
                next: style_at(data, caret, &self.type_style),
                foreground,
            });
            return;
        }
        if let Err(e) = self.engine.add_layer(Some("Text".into())) {
            self.set_status(e.to_string(), true);
            return;
        }
        let next = CharStyle { color: foreground, ..self.type_style.clone() };
        // The click marks the baseline of the first line.
        let mut data = TextData::new((0.0, 0.0), self.type_align);
        let baseline = data.layout(&next).lines[0].baseline;
        data.matrix = [1.0, 0.0, 0.0, 1.0, p.x, p.y - baseline];
        let Some(layer) = self.engine.active.as_mut().and_then(|a| a.current_layer_mut()) else {
            return;
        };
        layer.text = Some(Box::new(data));
        self.text_session = Some(Session { layer: layer.id.clone(), caret: 0, anchor: 0, before: None, next, foreground });
    }

    /// The caret position for a canvas point, if it is on or near the edited text.
    fn caret_at(&self, p: Pos2, anywhere: bool) -> Option<usize> {
        let data = self.session_data()?;
        let local = text::apply(text::invert(data.matrix)?, (p.x, p.y));
        let layout = data.layout(&self.text_session.as_ref()?.next);
        let near = layout.lines.iter().any(|l| {
            local.1 >= l.top - 8.0 && local.1 < l.bottom + 8.0 && local.0 >= layout.x[l.start] - 12.0 && local.0 <= layout.x[l.end] + 12.0
        });
        let near = near || data.boxed.is_some_and(|b| (0.0..b[0]).contains(&local.0) && (0.0..b[1]).contains(&local.1));
        (anywhere || near).then(|| layout.hit(local))
    }

    pub(super) fn handle_type(&mut self, response: &egui::Response, painter: &egui::Painter, canvas: Rect, to_canvas: &dyn Fn(Pos2) -> Pos2) {
        let pressed = response.is_pointer_button_down_on() && response.ctx.input(|i| i.pointer.primary_pressed());
        let shift = response.ctx.input(|i| i.modifiers.shift);
        let point = response.interact_pointer_pos().map(to_canvas);
        if let (true, Some(p)) = (pressed, point) {
            // Release focus from a panel field so that typing goes to the canvas.
            response.ctx.memory_mut(|m| {
                if let Some(id) = m.focused() {
                    m.surrender_focus(id);
                }
            });
            match self.caret_at(p, false) {
                Some(caret) => {
                    let next = self.session_data().map(|d| style_at(d, caret, &self.type_style));
                    if let (Some(s), Some(next)) = (&mut self.text_session, next) {
                        s.caret = caret;
                        s.next = next;
                        if !shift {
                            s.anchor = caret;
                        }
                    }
                }
                None => {
                    self.finish_type();
                    self.begin_type(p);
                }
            }
        } else if let (true, Some(p)) = (response.dragged_by(egui::PointerButton::Primary), point)
            && let Some(origin) = response.ctx.input(|i| i.pointer.press_origin()).map(to_canvas)
            && self.text_session.as_ref().is_some_and(|s| s.before.is_none())
            && self.session_data().is_some_and(TextData::is_empty)
        {
            // Dragging out from a new, empty layer draws its text box.
            let size = (p - origin).abs();
            if size.x * self.zoom > 8.0 && size.y * self.zoom > 8.0 {
                let corner = origin.min(p);
                self.change_type(|d| {
                    d.matrix = [1.0, 0.0, 0.0, 1.0, corner.x, corner.y];
                    d.boxed = Some([size.x, size.y]);
                });
            }
        } else if let (true, Some(p)) = (response.dragged_by(egui::PointerButton::Primary), point)
            && let Some(caret) = self.caret_at(p, true)
            && let Some(s) = &mut self.text_session
        {
            s.caret = caret;
        }
        if response.double_clicked() || response.triple_clicked() {
            let range = self.session_data().zip(self.text_session.as_ref()).map(|(d, s)| {
                if response.triple_clicked() { (0, d.len()) } else { word(d, s.caret) }
            });
            if let (Some((a, b)), Some(s)) = (range, &mut self.text_session) {
                (s.anchor, s.caret) = (a, b);
            }
        }
        self.draw_type_marks(painter, canvas);
    }

    /// Selection highlight, caret and baselines of the edited text.
    fn draw_type_marks(&self, painter: &egui::Painter, canvas: Rect) {
        let (Some(s), Some(data)) = (&self.text_session, self.session_data()) else {
            return;
        };
        let layout = data.layout(&s.next);
        let screen = |x: f32, y: f32| {
            let (cx, cy) = text::apply(data.matrix, (x, y));
            Turned::flipped(canvas.center(), self.view_angle, self.view_flip).on(canvas.min + egui::vec2(cx, cy) * self.zoom)
        };
        let (from, to) = s.range();
        if let Some([w, h]) = data.boxed {
            let corners = vec![screen(0.0, 0.0), screen(w, 0.0), screen(w, h), screen(0.0, h)];
            painter.add(Shape::closed_line(corners, Stroke::new(1.0_f32, Color32::from_rgb(56, 189, 248))));
        }
        for line in &layout.lines {
            let (a, b) = (from.max(line.start), to.min(line.end));
            if a < b {
                let corners = vec![
                    screen(layout.x[a], line.top),
                    screen(layout.x[b], line.top),
                    screen(layout.x[b], line.bottom),
                    screen(layout.x[a], line.bottom),
                ];
                painter.add(Shape::convex_polygon(corners, Color32::from_rgba_unmultiplied(60, 140, 255, 90), Stroke::NONE));
            }
            painter.line_segment(
                [screen(layout.x[line.start], line.baseline), screen(layout.x[line.end], line.baseline)],
                Stroke::new(1.0_f32, Color32::from_rgb(56, 189, 248)),
            );
        }
        let line = layout.lines[layout.line_of(s.caret)];
        let ends = [screen(layout.x[s.caret], line.top), screen(layout.x[s.caret], line.bottom)];
        painter.line_segment(ends, Stroke::new(3.0_f32, Color32::BLACK));
        painter.line_segment(ends, Stroke::new(1.0_f32, Color32::WHITE));
    }

    /// Keyboard input while editing. Runs before the shortcuts and takes what it uses.
    pub(super) fn type_keys(&mut self, ctx: &egui::Context) {
        if self.text_session.is_none() {
            return;
        }
        // Leaving the tool, the layer or the document ends the edit.
        if self.tool != ToolKind::Type || self.screen != super::Screen::Editor || self.session_data().is_none() {
            self.finish_type();
            return;
        }
        let picked = self.fg_color;
        if self.color_picker.is_none()
            && let Some(s) = &mut self.text_session
            && s.foreground != picked
        {
            s.foreground = picked;
            self.style_type(|style| style.color = picked);
        }
        if ctx.wants_keyboard_input() || self.color_picker.is_some() {
            return;
        }
        let events = ctx.input_mut(|i| {
            let mut mine = Vec::new();
            i.events.retain(|e| {
                let take = match e {
                    Event::Text(_) | Event::Paste(_) | Event::Copy | Event::Cut => true,
                    Event::Key { key, modifiers, .. } => {
                        !modifiers.command
                            || matches!(key, Key::A | Key::B | Key::I | Key::Enter | Key::ArrowLeft | Key::ArrowRight)
                    }
                    _ => false,
                };
                if take {
                    mine.push(e.clone());
                }
                !take
            });
            mine
        });
        // A remaining command shortcut (save, undo...) acts on the finished text.
        if ctx.input(|i| i.events.iter().any(|e| matches!(e, Event::Key { pressed: true, .. }))) {
            self.finish_type();
            return;
        }
        for event in events {
            self.type_event(ctx, event);
            if self.text_session.is_none() {
                break;
            }
        }
    }

    fn type_event(&mut self, ctx: &egui::Context, event: Event) {
        let Some(data) = self.session_data().cloned() else {
            return;
        };
        let Some(s) = &self.text_session else {
            return;
        };
        let (from, to) = s.range();
        let (caret, next, len) = (s.caret, s.next.clone(), data.len());
        let mut insert = None;
        let mut move_to = None;
        match event {
            Event::Text(t) | Event::Paste(t) => insert = Some((from, to, t.replace('\r', ""))),
            Event::Copy | Event::Cut if from < to => {
                ctx.copy_text(data.slice(from, to).to_string());
                if event == Event::Cut {
                    insert = Some((from, to, String::new()));
                }
            }
            Event::Key { key, pressed: true, modifiers, .. } => {
                let layout = data.layout(&next);
                let line = layout.lines[layout.line_of(caret)];
                match key {
                    Key::Escape => return self.finish_type(),
                    Key::Enter if modifiers.command => return self.finish_type(),
                    Key::Enter => insert = Some((from, to, "\n".into())),
                    Key::Backspace if from == to && from > 0 => insert = Some((from - 1, to, String::new())),
                    Key::Delete if from == to && to < len => insert = Some((from, to + 1, String::new())),
                    Key::Backspace | Key::Delete if from < to => insert = Some((from, to, String::new())),
                    Key::ArrowLeft => move_to = Some(if modifiers.command { word(&data, caret.saturating_sub(1)).0 } else { caret.saturating_sub(1) }),
                    Key::ArrowRight => move_to = Some(if modifiers.command { word(&data, (caret + 1).min(len)).1 } else { (caret + 1).min(len) }),
                    Key::Home => move_to = Some(line.start),
                    Key::End => move_to = Some(line.end),
                    Key::ArrowUp => move_to = Some(layout.hit((layout.x[caret], line.top - 1.0))),
                    Key::ArrowDown => move_to = Some(layout.hit((layout.x[caret], line.bottom + 1.0))),
                    Key::A if modifiers.command => {
                        if let Some(s) = &mut self.text_session {
                            (s.anchor, s.caret) = (0, len);
                        }
                    }
                    Key::B if modifiers.command => {
                        let on = !self.current_style().bold;
                        self.style_type(|c| c.bold = on);
                    }
                    Key::I if modifiers.command => {
                        let on = !self.current_style().italic;
                        self.style_type(|c| c.italic = on);
                    }
                    _ => {}
                }
                if let (Some(at), Some(s)) = (move_to, &mut self.text_session) {
                    s.caret = at;
                    if !modifiers.shift {
                        s.anchor = at;
                    }
                    s.next = style_at(&data, at, &next);
                }
            }
            _ => {}
        }
        if let Some((a, b, with)) = insert {
            let end = a + with.chars().count();
            self.change_type(|d| d.replace(a, b, &with, &next));
            if let Some(s) = &mut self.text_session {
                (s.caret, s.anchor) = (end, end);
            }
        }
    }

    /// The style the character controls show.
    pub(super) fn current_style(&self) -> CharStyle {
        if let (Some(s), Some(data)) = (&self.text_session, self.session_data()) {
            let (from, to) = s.range();
            return if from < to { data.styles[from].clone() } else { s.next.clone() };
        }
        self.engine
            .active
            .as_ref()
            .and_then(|a| a.current_layer())
            .and_then(|l| l.text.as_ref()?.styles.first().cloned())
            .unwrap_or_else(|| self.type_style.clone())
    }

    /// The alignment and line spacing the paragraph controls show.
    pub(super) fn current_paragraph(&self) -> (u8, Option<f32>) {
        self.engine
            .active
            .as_ref()
            .and_then(|a| a.current_layer())
            .and_then(|l| l.text.as_ref().map(|t| (t.align, t.leading)))
            .unwrap_or((self.type_align, None))
    }

    /// One undo step for a change made outside an editing session, however long the drag.
    fn remember_type(&mut self) -> bool {
        let layer = self.engine.active.as_ref().and_then(|a| a.current_layer());
        if !layer.is_some_and(|l| l.text.is_some() && !l.locked) {
            return false;
        }
        if !self.type_undo_taken {
            self.engine.push_undo_snapshot("Type");
            self.type_undo_taken = true;
        }
        true
    }

    /// Applies a character change to the selected characters. With nothing selected it
    /// affects what is typed next, or the whole layer when no text is being edited.
    pub(super) fn style_type(&mut self, change: impl Fn(&mut CharStyle)) {
        if let Some(s) = &mut self.text_session {
            let (from, to) = s.range();
            change(&mut s.next);
            if from < to {
                self.change_type(|d| d.styles[from..to].iter_mut().for_each(&change));
            }
        } else if self.remember_type() {
            self.change_type(|d| d.styles.iter_mut().for_each(&change));
        } else {
            change(&mut self.type_style);
        }
    }

    pub(super) fn style_paragraph(&mut self, align: u8, leading: Option<f32>) {
        if self.text_session.is_some() || self.remember_type() {
            self.change_type(|d| (d.align, d.leading) = (align, leading));
        } else {
            self.type_align = align;
        }
    }
}
