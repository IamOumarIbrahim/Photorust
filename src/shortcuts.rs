//! Photoshop muscle memory: layer, opacity and view keys, and the mouse wheel.
use eframe::egui::{self, Event, Key, MouseWheelUnit, Rect, Vec2};

use super::*;

const DIGITS: [Key; 10] = [
    Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5,
    Key::Num6, Key::Num7, Key::Num8, Key::Num9, Key::Num0,
];

impl PhotoRustApp {
    pub(super) fn open_picture(&mut self) {
        self.open_native_file_dialog(FileDialogKind::Open);
    }

    pub(super) fn fit_on_screen(&mut self) {
        self.pan = Vec2::ZERO;
        let size = self.engine.check_project().map(|m| Vec2::new(m.width as f32, m.height as f32));
        if let Some(size) = size
            && self.viewport_size.min_elem() > 40.0
        {
            let room = self.viewport_size - Vec2::splat(40.0);
            self.zoom = (room.x / size.x).min(room.y / size.y).clamp(0.05, 16.0);
        }
    }

    /// Wheel scrolls, Ctrl+wheel scrolls sideways, Alt+wheel zooms at the pointer.
    pub(super) fn handle_wheel(&mut self, ui: &egui::Ui, response: &egui::Response, viewport: Rect) {
        self.viewport_size = viewport.size();
        if !response.hovered() {
            return;
        }
        let Some(pointer) = response.hover_pos() else { return };
        for event in ui.input(|i| i.events.clone()) {
            let factor = match event {
                Event::MouseWheel { unit, delta, modifiers } => {
                    let points = delta * if unit == MouseWheelUnit::Point { 1.0 } else { 50.0 };
                    let amount = if points.y != 0.0 { points.y } else { points.x };
                    if modifiers.alt && amount != 0.0 {
                        Some(if amount > 0.0 { 1.1 } else { 1.0 / 1.1 })
                    } else {
                        self.pan += if modifiers.ctrl || modifiers.command { Vec2::new(amount, 0.0) } else { points };
                        None
                    }
                }
                Event::Zoom(factor) => Some(factor),
                _ => None,
            };
            if let Some(factor) = factor {
                let zoom = (self.zoom * factor).clamp(0.05, 16.0);
                let from_center = pointer - viewport.center();
                self.pan = from_center - (from_center - self.pan) * (zoom / self.zoom);
                self.zoom = zoom;
            }
        }
    }

    /// Returns true when a key was used here.
    pub(super) fn handle_parity_keys(&mut self, ctx: &egui::Context) -> bool {
        let (ctrl, alt, shift) =
            ctx.input(|i| (i.modifiers.ctrl || i.modifiers.command, i.modifiers.alt, i.modifiers.shift));
        let pressed = |key: Key| ctx.input(|i| i.key_pressed(key));

        let copy = ctx.input(|i| i.events.contains(&Event::Copy));
        if ctrl && alt && shift && pressed(Key::W) {
            self.open_export_dialog();
        } else if ctrl && !shift && !alt && pressed(Key::F) {
            self.search = Some(Default::default());
        } else if ctrl && shift && pressed(Key::F) {
            self.start_fade();
        } else if ctrl && alt && pressed(Key::I) {
            self.open_size_dialog(false);
        } else if ctrl && alt && (pressed(Key::C) || copy) {
            self.open_size_dialog(true);
        } else if ctrl && shift && pressed(Key::N) {
            let added = self.engine.add_layer(None).map(|_| ());
            self.report(added);
        } else if ctrl && alt && pressed(Key::G) {
            let done = self.engine.toggle_clipping();
            self.report(done);
            self.force_full_upload = true;
        } else if ctrl && pressed(Key::G) {
            let done = if shift { self.engine.ungroup() } else { self.engine.group_active_layer() };
            self.report(done);
        } else if ctrl && pressed(Key::E) {
            let merged = if shift { self.engine.merge_visible() } else { self.engine.merge_down() };
            self.report(merged);
        } else if ctrl && (pressed(Key::CloseBracket) || pressed(Key::CloseCurlyBracket)) {
            self.arrange_layer(true, shift);
        } else if ctrl && (pressed(Key::OpenBracket) || pressed(Key::OpenCurlyBracket)) {
            self.arrange_layer(false, shift);
        } else if !ctrl && !alt && pressed(Key::Tab) {
            self.panels_hidden = !self.panels_hidden;
            self.tab_used = true;
        } else if !ctrl && !alt && (pressed(Key::OpenCurlyBracket) || (shift && pressed(Key::OpenBracket))) {
            self.brush_hardness = (self.brush_hardness - 0.25).max(0.0);
        } else if !ctrl && !alt && (pressed(Key::CloseCurlyBracket) || (shift && pressed(Key::CloseBracket))) {
            self.brush_hardness = (self.brush_hardness + 0.25).min(1.0);
        } else if !ctrl && shift && pressed(Key::G) {
            let next = if self.tool == ToolKind::Gradient { ToolKind::Fill } else { ToolKind::Gradient };
            self.select_tool(next);
        } else if !ctrl && shift && pressed(Key::O) {
            let next = match self.tool {
                ToolKind::Dodge => ToolKind::Burn,
                ToolKind::Burn => ToolKind::Sponge,
                _ => ToolKind::Dodge,
            };
            self.select_tool(next);
        } else if !ctrl && shift && pressed(Key::M) {
            let next = if self.tool == ToolKind::MarqueeRect { ToolKind::MarqueeEllipse } else { ToolKind::MarqueeRect };
            self.select_tool(next);
        } else if !ctrl && shift && pressed(Key::L) {
            let next = if self.tool == ToolKind::Lasso { ToolKind::PolygonLasso } else { ToolKind::Lasso };
            self.select_tool(next);
        } else if !ctrl && shift && pressed(Key::U) {
            let next = if self.tool == ToolKind::Rect { ToolKind::Ellipse } else { ToolKind::Rect };
            self.select_tool(next);
        } else if let Some(digit) = DIGITS.iter().position(|&k| !ctrl && !alt && pressed(k)) {
            self.set_opacity((digit + 1) as f32 / 10.0);
        } else {
            return false;
        }
        true
    }

    pub(super) fn report(&mut self, result: crate::error::Result<()>) {
        match result {
            Ok(()) => self.force_full_upload = true,
            Err(e) => self.set_status(e.to_string(), true),
        }
    }

    pub(super) fn arrange_layer(&mut self, up: bool, all_the_way: bool) {
        let Some(active) = &self.engine.active else { return };
        let (from, top) = (active.active_layer, active.layers.len() - 1);
        let floor = usize::from(active.layers[0].background);
        if from < floor {
            return;
        }
        let to = match (up, all_the_way) {
            (true, true) => top,
            (true, false) => (from + 1).min(top),
            (false, true) => floor,
            (false, false) => from.saturating_sub(1).max(floor),
        };
        let moved = self.engine.move_layer(from, to);
        self.report(moved);
    }

    /// Number keys set the brush opacity on painting tools, otherwise the layer's.
    fn set_opacity(&mut self, value: f32) {
        if matches!(self.tool, ToolKind::Brush | ToolKind::Eraser | ToolKind::CloneStamp | ToolKind::Healing) {
            self.brush_opacity = value;
        } else if let Some(active) = self.engine.active.as_mut()
            && let Some(layer) = active.current_layer_mut()
            && !layer.locked
        {
            layer.opacity = value;
            active.mark_dirty();
            self.force_full_upload = true;
        }
    }
}
