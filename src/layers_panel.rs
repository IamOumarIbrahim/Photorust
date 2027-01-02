//! The Layers panel: header, layer rows with their effect list, right-click menu and footer.

use eframe::egui::{self, Color32, CursorIcon, Pos2, Rect, Sense, Stroke, Vec2};

use super::mask_ui::ADJUSTMENTS;
use super::{Icon, PhotoRustApp, draw_icon, icon_button};
use crate::style::{BlendMode, EffectKind, LayerStyle};

/// The effects in the order the Layer Style dialog lists them.
const EFFECTS: [EffectKind; 6] = [
    EffectKind::Stroke,
    EffectKind::InnerShadow,
    EffectKind::InnerGlow,
    EffectKind::ColorOverlay,
    EffectKind::OuterGlow,
    EffectKind::DropShadow,
];

#[derive(Clone, Copy)]
enum Action {
    Style(usize, Option<EffectKind>),
    Duplicate(usize),
    NewLayer,
    MergeDown(usize),
    ExportAs,
    Rasterize(usize),
    Delete(usize),
    Rename(usize),
    ToggleVisible(usize),
    ToggleLock(usize),
    CopyStyle(usize),
    PasteStyle(usize),
    ClearStyle(usize),
    /// Eye of the "Effects" row (`None`) or of one effect.
    ToggleEffect(usize, Option<EffectKind>),
    MergeVisible,
    Flatten,
    Group,
    Ungroup,
    Clip(usize),
    AddMask,
    DeleteMask,
    InvertMask,
    ToggleMask,
    EditMask(usize, bool),
    /// Shows the mask itself on the canvas, or the picture again.
    ViewMask(usize),
    Adjust(crate::filters::Filter),
}

impl PhotoRustApp {
    pub(super) fn render_layers_tab(&mut self, ui: &mut egui::Ui) {
        filter_row(ui);
        self.panel_options(ui);
        self.layers_header(ui);
        let Some(active) = self.engine.active.as_ref() else {
            return;
        };
        let (current, count) = (active.active_layer, active.layers.len());
        let mut select = None;
        let mut action = None;
        let mut rename = None;
        let mut rows = Vec::with_capacity(count);
        self.layer_rows.clear();
        egui::ScrollArea::vertical()
            .id_salt("layer_rows")
            .max_height((ui.available_height() - 30.0).max(40.0))
            .auto_shrink(false)
            .show(ui, |ui| {
                for idx in (0..count).rev() {
                    let thumb = self.thumbnail(ui.ctx(), idx);
                    let Some(layer) = self.engine.active.as_ref().and_then(|a| a.layers.get(idx)) else {
                        continue;
                    };
                    let (id, name, visible, locked) =
                        (layer.id.clone(), layer.name.clone(), layer.visible, layer.locked);
                    let style = layer.style.clone();
                    let (group, adjustment) = (layer.group, layer.adjustment.is_some());
                    // Members of a group and clipped layers sit further in.
                    let indent = if layer.parent.is_some() { 14.0 } else { 0.0 } + if layer.clipped { 14.0 } else { 0.0 };
                    let mask_off = layer.mask.as_ref().map(|m| m.disabled);
                    let mask_active = self.mask_edit.as_deref() == Some(id.as_str());
                    let (rect, row) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), (self.layout.thumbnail_size as f32 + 16.0).max(32.0)),
                        Sense::click_and_drag(),
                    );
                    rows.push((idx, rect));
                    let fill = if idx == current {
                        ui.visuals().selection.bg_fill
                    } else {
                        ui.visuals().faint_bg_color
                    };
                    let color = ui.visuals().text_color();
                    ui.painter().rect_filled(rect, 0.0, fill);
                    let line = Stroke::new(1.0_f32, ui.visuals().widgets.noninteractive.bg_stroke.color);
                    ui.painter().vline(rect.left() + 32.0, rect.y_range(), line);
                    ui.painter().hline(rect.x_range(), rect.bottom(), line);
                    let cell = |x: f32| Rect::from_center_size(Pos2::new(x, rect.center().y), Vec2::splat(24.0));
                    let eye = ui
                        .interact(cell(rect.left() + 16.0), ui.id().with(("eye", idx)), Sense::click())
                        .on_hover_text("Toggle visibility");
                    draw_icon(ui.painter(), eye.rect, Icon::Eye(visible), color);
                    if eye.clicked() {
                        action = Some(Action::ToggleVisible(idx));
                    }
                    if group || adjustment {
                        let glyph = if group { Small::Group } else { Small::Adjustment };
                        paint_glyph(ui.painter(), Pos2::new(rect.left() + 50.0 + indent, rect.center().y), glyph, color);
                    } else if let Some(t) = thumb.filter(|_| self.layout.thumbnail_size > 0) {
                        let size = self.thumbs.values().find(|h| h.id() == t).map_or(Vec2::splat(40.0), |h| h.size_vec2());
                        let size = size * (self.layout.thumbnail_size as f32 / size.x.max(size.y)).min(1.0);
                        let at = Rect::from_center_size(Pos2::new(rect.left() + 52.0 + indent, rect.center().y), size);
                        ui.painter().image(t, at, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                    }
                    let lock = ui
                        .interact(cell(rect.right() - 16.0), ui.id().with(("lock", idx)), Sense::click())
                        .on_hover_text("Lock layer");
                    draw_icon(ui.painter(), lock.rect, Icon::Lock(locked), color);
                    if lock.clicked() {
                        action = Some(Action::ToggleLock(idx));
                    }
                    // "fx" and a chevron mark a layer with effects, and fold their list.
                    let open = !self.folded_effects.contains(&id);
                    if style.has_effects() {
                        let mark = Rect::from_min_max(
                            Pos2::new(rect.right() - 68.0, rect.top() + 12.0),
                            Pos2::new(rect.right() - 30.0, rect.bottom() - 12.0),
                        );
                        let fold = ui
                            .interact(mark, ui.id().with(("fx", idx)), Sense::click())
                            .on_hover_text("Show or hide the effect list");
                        ui.painter().text(
                            mark.left_center(),
                            egui::Align2::LEFT_CENTER,
                            "fx",
                            egui::FontId::proportional(14.0),
                            color,
                        );
                        let c = Pos2::new(mark.right() - 8.0, mark.center().y);
                        let d = if open { 3.0 } else { -3.0 };
                        ui.painter().add(egui::Shape::line(
                            vec![c + Vec2::new(-4.0, d * 0.7), c + Vec2::new(0.0, -d * 0.7), c + Vec2::new(4.0, d * 0.7)],
                            Stroke::new(1.5_f32, color),
                        ));
                        if fold.clicked() {
                            if open {
                                self.folded_effects.insert(id.clone());
                            } else {
                                self.folded_effects.remove(&id);
                            }
                        }
                    }
                    let name_rect = Rect::from_min_max(
                        Pos2::new(rect.left() + indent + if mask_off.is_some() { 112.0 } else { 78.0 }, rect.top() + 12.0),
                        Pos2::new(rect.right() - 70.0, rect.bottom() - 12.0),
                    );
                    let mut on_mask = false;
                    if let Some(off) = mask_off {
                        let at = Rect::from_center_size(Pos2::new(rect.left() + 90.0 + indent, rect.center().y), Vec2::splat(30.0));
                        let mask = ui
                            .interact(at, ui.id().with(("mask", idx)), Sense::click())
                            .on_hover_text("Layer mask: click to paint on it, Shift+click to disable");
                        ui.painter().rect_filled(at, 0.0, Color32::from_gray(225));
                        paint_glyph(ui.painter(), at.center(), Small::Mask, Color32::from_gray(40));
                        if mask_active {
                            ui.painter().rect_stroke(at, 0.0, Stroke::new(2.0_f32, Color32::WHITE), egui::StrokeKind::Outside);
                        }
                        if off {
                            let red = Stroke::new(2.0_f32, Color32::RED);
                            ui.painter().line_segment([at.left_top(), at.right_bottom()], red);
                            ui.painter().line_segment([at.right_top(), at.left_bottom()], red);
                        }
                        if mask.clicked() {
                            on_mask = true;
                            let (shift, alt) = ui.input(|i| (i.modifiers.shift, i.modifiers.alt));
                            action = Some(match (shift, alt) {
                                (true, _) => Action::ToggleMask,
                                (_, true) => Action::ViewMask(idx),
                                _ => Action::EditMask(idx, true),
                            });
                            select = Some(idx);
                        }
                    }
                    match self.editing_layer_name.as_mut() {
                        Some((edit, draft)) if *edit == idx => {
                            let field = ui.put(name_rect, egui::TextEdit::singleline(draft));
                            field.request_focus();
                            if ui.input(|i| i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Escape))
                                || field.clicked_elsewhere()
                            {
                                rename = Some((idx, draft.trim().to_string()));
                            }
                        }
                        _ => {
                            ui.painter().with_clip_rect(name_rect).text(
                                name_rect.left_center(),
                                egui::Align2::LEFT_CENTER,
                                &name,
                                egui::FontId::proportional(13.0),
                                color,
                            );
                        }
                    }
                    self.layer_rows.push((idx, rect));
                    // Alt+click on the line between two layers clips the upper one.
                    let line = row.interact_pointer_pos().filter(|_| row.clicked() && ui.input(|i| i.modifiers.alt));
                    if let Some(at) = line {
                        if at.y > rect.bottom() - 8.0 {
                            action = Some(Action::Clip(idx));
                        } else if at.y < rect.top() + 8.0 && idx + 1 < self.engine.active.as_ref().map_or(0, |a| a.layers.len()) {
                            action = Some(Action::Clip(idx + 1));
                        }
                    }
                    if row.clicked() && line.is_some() {
                    } else if row.clicked() || row.secondary_clicked() {
                        select = Some(idx);
                        // Clicking the picture or name goes back to painting pixels.
                        if !on_mask && row.clicked() {
                            action = Some(Action::EditMask(idx, false));
                        }
                    }
                    // Double-click: the name renames, anywhere else on the row opens Layer Style.
                    if row.double_clicked() {
                        let font = egui::FontId::proportional(13.0);
                        let text = ui.fonts(|f| f.layout_no_wrap(name.clone(), font, Color32::WHITE).size());
                        let hit = Rect::from_min_size(
                            name_rect.min,
                            Vec2::new(text.x.min(name_rect.width()), name_rect.height()),
                        );
                        if row.interact_pointer_pos().is_some_and(|p| hit.contains(p)) {
                            action = Some(Action::Rename(idx));
                        } else {
                            action = Some(Action::Style(idx, None));
                        }
                    }
                    let can_paste = self.copied_style.is_some();
                    row.context_menu(|ui| {
                        let typed = self.engine.active.as_ref().and_then(|a| a.layers.get(idx)).is_some_and(|l| l.text.is_some());
                        layer_menu(ui, idx, count, visible, locked, typed, &style, can_paste, &mut action);
                    });
                    if row.drag_started_by(egui::PointerButton::Primary) {
                        self.drag_layer = Some(idx);
                    }
                    if self.drag_layer.is_some() && (row.dragged() || row.drag_stopped()) {
                        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                    }
                    if style.has_effects() && open {
                        effect_rows(ui, idx, &style, &mut action);
                    }
                    ui.add_space(2.0);
                }
            });
        self.thumbs_stale = false;
        #[cfg(test)]
        {
            self.row_rects = rows.iter().map(|r| r.1).collect();
        }

        // The dragged row lands on whichever row the pointer is over.
        if let Some(from) = self.drag_layer
            && let Some(p) = ui.input(|i| i.pointer.interact_pos())
        {
            let target = rows.iter().min_by(|a, b| {
                (a.1.center().y - p.y).abs().total_cmp(&(b.1.center().y - p.y).abs())
            });
            if let Some(&(to, rect)) = target {
                if to != from {
                    let y = if to > from { rect.top() } else { rect.bottom() };
                    ui.painter().hline(rect.x_range(), y, Stroke::new(2.0_f32, Color32::from_rgb(56, 189, 248)));
                }
                if ui.input(|i| i.pointer.any_released()) {
                    if self.engine.move_layer(from, to).is_ok() {
                        self.force_full_upload = true;
                    }
                    self.drag_layer = None;
                }
            }
        }
        if let Some(idx) = select {
            self.engine.set_active_layer(idx);
            self.force_full_upload = true;
        }
        if let Some((idx, name)) = rename {
            if let Some(a) = self.engine.active.as_mut()
                && !name.is_empty()
                && idx < a.layers.len()
            {
                a.layers[idx].name = name;
                a.dirty = true;
            }
            self.editing_layer_name = None;
        }
        self.layers_footer(ui, current, &mut action);
        if let Some(action) = action {
            self.run_layer_action(action);
        }
    }

    /// Thumbnail size and contents, kept with the layout.
    /// Layer > Layer Style: the dialog, on Blending Options or one effect.
    pub(super) fn layer_style_menu(&mut self, ui: &mut egui::Ui) {
        let Some(current) = self.engine.active.as_ref().map(|a| a.active_layer) else { return };
        let mut chosen = ui.button("Blending Options…").clicked().then_some(None);
        ui.separator();
        for kind in EFFECTS {
            if ui.button(format!("{}…", kind.label())).clicked() {
                chosen = Some(Some(kind));
            }
        }
        let mut action = chosen.map(|kind| Action::Style(current, kind));
        let styled = self.engine.active.as_ref().and_then(|a| a.layers.get(current)).is_some_and(|l| l.style != LayerStyle::default());
        ui.separator();
        if ui.add_enabled(styled, egui::Button::new("Copy Layer Style")).clicked() {
            action = Some(Action::CopyStyle(current));
        }
        if ui.add_enabled(self.copied_style.is_some(), egui::Button::new("Paste Layer Style")).clicked() {
            action = Some(Action::PasteStyle(current));
        }
        if ui.add_enabled(styled, egui::Button::new("Clear Layer Style")).clicked() {
            action = Some(Action::ClearStyle(current));
        }
        if let Some(action) = action {
            ui.close_menu();
            self.run_layer_action(action);
        }
    }

    fn panel_options(&mut self, ui: &mut egui::Ui) {
        let before = (self.layout.thumbnail_size, self.layout.thumbnail_layer_bounds);
        let menu = ui.menu_button("     ", |ui| {
            ui.label("Thumbnail Size");
            for (name, size) in [("None", 0), ("Small", 24), ("Medium", 36), ("Large", 56)] {
                ui.radio_value(&mut self.layout.thumbnail_size, size, name);
            }
            ui.separator();
            ui.label("Thumbnail Contents");
            ui.radio_value(&mut self.layout.thumbnail_layer_bounds, true, "Layer Bounds");
            ui.radio_value(&mut self.layout.thumbnail_layer_bounds, false, "Entire Document");
        });
        // Drawn as lines, because the font has no menu glyph.
        let (middle, ink) = (menu.response.rect.center(), ui.visuals().text_color());
        for dy in [-4.0, 0.0, 4.0] {
            ui.painter().hline(middle.x - 6.0..=middle.x + 6.0, middle.y + dy, egui::Stroke::new(1.5_f32, ink));
        }
        // Named for screen readers and tests.
        menu.response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Panel Options"));
        menu.response.on_hover_text("Panel Options");
        if before != (self.layout.thumbnail_size, self.layout.thumbnail_layer_bounds) {
            self.thumbs.clear();
            if let Err(e) = self.engine.config_store.save_layout_config(&self.layout) {
                self.set_status(format!("Failed to save setting: {e}"), true);
            }
        }
    }

    /// Blend mode, opacity, lock and fill of the active layer.
    fn layers_header(&mut self, ui: &mut egui::Ui) {
        let Some(active) = self.engine.active.as_ref() else {
            return;
        };
        let idx = active.active_layer;
        let Some(layer) = active.layers.get(idx) else {
            return;
        };
        let locked = layer.locked;
        // `None` is Pass Through, which only groups offer.
        let group = layer.group;
        let mut blend = (!group || layer.isolated).then_some(layer.style.blend);
        let (mut opacity, mut fill) = (layer.opacity * 100.0, layer.style.fill_opacity * 100.0);
        fn percent(v: &mut f32) -> egui::DragValue<'_> {
            egui::DragValue::new(v).range(0.0..=100.0).max_decimals(0).suffix("%")
        }
        let (mut blend_changed, mut value_changed, mut toggle_lock) = (false, false, false);
        ui.horizontal(|ui| {
            ui.add_enabled_ui(!locked, |ui| {
                egui::ComboBox::from_id_salt("layer_blend")
                    .width((ui.available_width() - 120.0).max(70.0))
                    .selected_text(blend.map_or("Pass Through", BlendMode::label))
                    .show_ui(ui, |ui| {
                        if group {
                            blend_changed |= ui.selectable_value(&mut blend, None, "Pass Through").changed();
                        }
                        for mode in BlendMode::ALL {
                            blend_changed |= ui.selectable_value(&mut blend, Some(mode), mode.label()).changed();
                        }
                    });
                ui.label("Opacity:");
                value_changed |= ui.add(percent(&mut opacity)).changed();
            });
        });
        ui.horizontal(|ui| {
            ui.label("Lock:");
            for (glyph, tip) in [(Small::Checker, "Lock transparency"), (Small::Brush, "Lock pixels"), (Small::Move, "Lock position"), (Small::Frame, "Lock nesting")] {
                later_icon(ui, glyph, tip);
            }
            toggle_lock = icon_button(ui, Icon::Lock(locked), "Lock layer").clicked();
            ui.add_enabled_ui(!locked, |ui| {
                ui.add_space((ui.available_width() - 90.0).max(0.0));
                ui.label("Fill:");
                value_changed |= ui.add(percent(&mut fill)).changed();
            });
        });
        ui.separator();
        if blend_changed {
            self.engine.push_undo_snapshot("Blend Change");
        }
        if (blend_changed || value_changed)
            && let Some(a) = self.engine.active.as_mut()
        {
            let layer = &mut a.layers[idx];
            layer.isolated = group && blend.is_some();
            layer.style.blend = blend.unwrap_or_default();
            layer.style.fill_opacity = fill / 100.0;
            layer.opacity = opacity / 100.0;
            a.mark_dirty();
            self.force_full_upload = true;
        }
        if toggle_lock {
            self.engine.toggle_lock(idx);
            self.force_full_upload = true;
        }
    }

    fn layers_footer(&mut self, ui: &mut egui::Ui, current: usize, action: &mut Option<Action>) {
        ui.separator();
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let mut result = Ok(());
            if icon_button(ui, Icon::Trash, "Delete layer (Delete)").clicked() {
                *action = Some(Action::Delete(current));
            }
            if icon_button(ui, Icon::Plus, "New layer").clicked() {
                result = self.engine.add_layer(None).map(|_| ());
                self.force_full_upload = true;
            }
            if glyph_button(ui, Small::Group, "Group layer (Ctrl+G)") {
                *action = Some(Action::Group);
            }
            ui.menu_button("Adj", |ui| {
                for filter in ADJUSTMENTS {
                    if ui.button(filter.label()).clicked() {
                        *action = Some(Action::Adjust(filter));
                        ui.close_menu();
                    }
                }
            })
            .response
            .on_hover_text("New adjustment layer");
            if glyph_button(ui, Small::Mask, "Add layer mask") {
                *action = Some(Action::AddMask);
            }
            ui.menu_button("fx", |ui| {
                if ui.button("Blending Options…").clicked() {
                    *action = Some(Action::Style(current, None));
                    ui.close_menu();
                }
                ui.separator();
                for kind in EFFECTS {
                    if ui.button(format!("{}…", kind.label())).clicked() {
                        *action = Some(Action::Style(current, Some(kind)));
                        ui.close_menu();
                    }
                }
            })
            .response
            .on_hover_text("Add a layer style");
            later_icon(ui, Small::Link, "Link layers");
            if let Err(e) = result {
                self.set_status(e.to_string(), true);
            }
        });
    }

    fn run_layer_action(&mut self, action: Action) {
        use Action::*;
        self.force_full_upload = true;
        let result = match action {
            Style(idx, page) => {
                self.open_style_editor_at(idx, page);
                Ok(())
            }
            Duplicate(idx) => {
                self.engine.set_active_layer(idx);
                self.engine.duplicate_active_layer().map(|_| ())
            }
            Delete(idx) => {
                self.engine.set_active_layer(idx);
                self.engine.delete_active_layer()
            }
            Rename(idx) => {
                let name = self.engine.active.as_ref().and_then(|a| a.layers.get(idx)).map(|l| l.name.clone());
                self.editing_layer_name = name.map(|n| (idx, n));
                Ok(())
            }
            ToggleVisible(idx) => {
                if let Some(a) = self.engine.active.as_mut() {
                    a.layers[idx].visible = !a.layers[idx].visible;
                    a.mark_dirty();
                }
                Ok(())
            }
            ToggleLock(idx) => {
                self.engine.toggle_lock(idx);
                Ok(())
            }
            CopyStyle(idx) => {
                self.copied_style = self.engine.active.as_ref().and_then(|a| a.layers.get(idx)).map(|l| l.style.clone());
                Ok(())
            }
            PasteStyle(idx) => match self.copied_style.clone() {
                Some(style) => self.engine.set_layer_style(idx, style),
                None => Ok(()),
            },
            ClearStyle(idx) => self.engine.set_layer_style(idx, LayerStyle::default()),
            ToggleEffect(idx, kind) => {
                let style = self.engine.active.as_ref().and_then(|a| a.layers.get(idx)).map(|l| l.style.clone());
                match style {
                    Some(mut style) => {
                        match kind {
                            Some(kind) => {
                                let e = style.effect_mut(kind);
                                e.hidden = !e.hidden;
                            }
                            None => style.effects_hidden = !style.effects_hidden,
                        }
                        self.engine.set_layer_style(idx, style)
                    }
                    None => Ok(()),
                }
            }
            MergeVisible => self.engine.merge_visible(),
            NewLayer => self.engine.add_layer(None).map(|_| ()),
            MergeDown(idx) => {
                self.engine.set_active_layer(idx);
                self.engine.merge_down()
            }
            ExportAs => {
                self.open_export_dialog();
                Ok(())
            }
            Rasterize(idx) => {
                self.engine.set_active_layer(idx);
                self.engine.rasterize_type();
                Ok(())
            }
            Group => self.engine.group_active_layer(),
            Ungroup => self.engine.ungroup(),
            Clip(idx) => {
                self.engine.set_active_layer(idx);
                self.engine.toggle_clipping()
            }
            AddMask => {
                let added = self.engine.add_mask();
                self.mask_edit = self.engine.active.as_ref().and_then(|a| a.current_layer()).map(|l| l.id.clone());
                added
            }
            DeleteMask => self.engine.delete_mask(),
            InvertMask => self.engine.invert_mask(),
            ToggleMask => self.engine.toggle_mask(),
            EditMask(idx, on) => {
                let id = self.engine.active.as_ref().and_then(|a| a.layers.get(idx)).map(|l| l.id.clone());
                self.mask_edit = id.filter(|_| on);
                if !on && self.view == super::View::Mask {
                    self.view = super::View::Picture;
                }
                Ok(())
            }
            ViewMask(idx) => {
                self.engine.set_active_layer(idx);
                self.mask_edit = self.engine.active.as_ref().and_then(|a| a.current_layer()).map(|l| l.id.clone());
                self.view = if self.view == super::View::Mask { super::View::Picture } else { super::View::Mask };
                Ok(())
            }
            Adjust(filter) => {
                // A new gradient map runs from the foreground to the background color.
                let filter = match filter {
                    crate::filters::Filter::GradientMap(..) => {
                        let (fg, bg) = (self.fg_color, self.bg_color);
                        crate::filters::Filter::GradientMap([fg[0], fg[1], fg[2]], [bg[0], bg[1], bg[2]])
                    }
                    other => other,
                };
                self.engine.add_adjustment_layer(filter)
            }
            Flatten => self.engine.flatten(),
        };
        if let Err(e) = result {
            self.set_status(e.to_string(), true);
        }
    }
}

#[derive(Clone, Copy)]
enum Small {
    Image,
    Adjustment,
    Type,
    Frame,
    Smart,
    Checker,
    Brush,
    Move,
    Group,
    Mask,
    Link,
}

/// A footer button drawn with one of the small icons.
fn glyph_button(ui: &mut egui::Ui, glyph: Small, tip: &str) -> bool {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
    let color = ui.visuals().text_color();
    paint_glyph(ui.painter(), rect.center(), glyph, color);
    response.on_hover_text(tip).clicked()
}

/// A greyed-out control from the reference screens that is not built yet.
fn later_icon(ui: &mut egui::Ui, glyph: Small, name: &str) {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::hover());
    resp.on_hover_text(format!("{name}: not available yet"));
    paint_glyph(ui.painter(), rect.center(), glyph, Color32::from_gray(140));
}

fn paint_glyph(p: &egui::Painter, c: Pos2, glyph: Small, col: Color32) {
    let pen = Stroke::new(1.4_f32, col);
    let at = |x: f32, y: f32| c + Vec2::new(x, y);
    let boxed = |a: Pos2, b: Pos2| {
        p.rect_stroke(Rect::from_two_pos(a, b), 1.0, pen, egui::StrokeKind::Middle);
    };
    let line = |a: Pos2, b: Pos2| {
        p.line_segment([a, b], pen);
    };
    match glyph {
        Small::Image => {
            boxed(at(-7.0, -6.0), at(7.0, 6.0));
            line(at(-7.0, 4.0), at(-1.0, -1.0));
            line(at(-1.0, -1.0), at(7.0, 6.0));
        }
        Small::Adjustment => {
            p.circle_stroke(c, 7.0, pen);
            p.rect_filled(Rect::from_two_pos(at(0.0, -5.0), at(4.0, 5.0)), 2.0, col);
        }
        Small::Type => {
            line(at(-6.0, -6.0), at(6.0, -6.0));
            line(at(0.0, -6.0), at(0.0, 7.0));
        }
        Small::Frame => {
            boxed(at(-5.0, -5.0), at(5.0, 5.0));
            for (x, y) in [(-5.0, -5.0), (5.0, -5.0), (-5.0, 5.0), (5.0, 5.0)] {
                p.rect_filled(Rect::from_center_size(at(x, y), Vec2::splat(3.5)), 0.0, col);
            }
        }
        Small::Smart => {
            boxed(at(-6.0, -7.0), at(6.0, 7.0));
            p.rect_filled(Rect::from_two_pos(at(0.0, 1.0), at(6.0, 7.0)), 0.0, col);
        }
        Small::Checker => {
            boxed(at(-7.0, -7.0), at(7.0, 7.0));
            for (x, y) in [(-7.0, -7.0), (0.0, 0.0)] {
                p.rect_filled(Rect::from_min_size(at(x, y), Vec2::splat(7.0)), 0.0, col);
            }
        }
        Small::Brush => {
            line(at(-3.0, 3.0), at(7.0, -7.0));
            p.circle_filled(at(-4.0, 4.0), 3.0, col);
        }
        Small::Move => {
            line(at(-8.0, 0.0), at(8.0, 0.0));
            line(at(0.0, -8.0), at(0.0, 8.0));
            for d in [-1.0, 1.0] {
                line(at(8.0 * d, 0.0), at(5.0 * d, -3.0));
                line(at(8.0 * d, 0.0), at(5.0 * d, 3.0));
                line(at(0.0, 8.0 * d), at(-3.0, 5.0 * d));
                line(at(0.0, 8.0 * d), at(3.0, 5.0 * d));
            }
        }
        Small::Group => {
            boxed(at(-8.0, -3.0), at(8.0, 6.0));
            line(at(-8.0, -3.0), at(-8.0, -6.0));
            line(at(-8.0, -6.0), at(-1.0, -6.0));
            line(at(-1.0, -6.0), at(1.0, -3.0));
        }
        Small::Mask => {
            boxed(at(-8.0, -6.0), at(8.0, 6.0));
            p.circle_filled(c, 3.5, col);
        }
        Small::Link => {
            boxed(at(-8.0, -3.0), at(1.0, 3.0));
            boxed(at(-1.0, -3.0), at(8.0, 3.0));
        }
    }
}

/// The layer filter bar.
fn filter_row(ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.add_enabled_ui(false, |ui| {
            egui::ComboBox::from_id_salt("layer_filter").width(86.0).selected_text("Kind").show_ui(ui, |_| {});
        });
        for (glyph, tip) in [(Small::Image, "Filter pixel layers"), (Small::Adjustment, "Filter adjustments"), (Small::Type, "Filter type"), (Small::Frame, "Filter shapes"), (Small::Smart, "Filter smart objects")] {
            later_icon(ui, glyph, tip);
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn layer_menu(
    ui: &mut egui::Ui,
    idx: usize,
    count: usize,
    visible: bool,
    locked: bool,
    typed: bool,
    style: &LayerStyle,
    can_paste: bool,
    action: &mut Option<Action>,
) {
    let mut item = |ui: &mut egui::Ui, enabled: bool, label: &str, chosen: Action| {
        if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
            *action = Some(chosen);
            ui.close_menu();
        }
    };
    let styled = *style != LayerStyle::default();
    item(ui, true, "New Layer", Action::NewLayer);
    item(ui, true, "New Group from Layer", Action::Group);
    item(ui, true, "Duplicate Layer", Action::Duplicate(idx));
    item(ui, !locked && count > 1, "Delete Layer", Action::Delete(idx));
    ui.separator();
    item(ui, true, "Export As…", Action::ExportAs);
    ui.separator();
    item(ui, idx > 0 && !locked, "Merge Down  Ctrl+E", Action::MergeDown(idx));
    item(ui, count > 1, "Merge Visible  Ctrl+Shift+E", Action::MergeVisible);
    item(ui, true, "Flatten Image", Action::Flatten);
    ui.separator();
    item(ui, true, if locked { "Unlock Layer" } else { "Lock Layer" }, Action::ToggleLock(idx));
    item(ui, true, "Rename Layer…", Action::Rename(idx));
    item(ui, true, if visible { "Hide Layer" } else { "Show Layer" }, Action::ToggleVisible(idx));
    ui.separator();
    item(ui, typed, "Rasterize Layer", Action::Rasterize(idx));
    item(ui, true, "Create or Release Clipping Mask  Ctrl+Alt+G", Action::Clip(idx));
    item(ui, true, "Ungroup Layers", Action::Ungroup);
    ui.separator();
    item(ui, !locked, "Blending Options…", Action::Style(idx, None));
    item(ui, styled, "Copy Layer Style", Action::CopyStyle(idx));
    item(ui, can_paste && !locked, "Paste Layer Style", Action::PasteStyle(idx));
    item(ui, styled && !locked, "Clear Layer Style", Action::ClearStyle(idx));
    ui.separator();
    item(ui, true, "Add Layer Mask", Action::AddMask);
    item(ui, true, "Invert Layer Mask", Action::InvertMask);
    item(ui, true, "Delete Layer Mask", Action::DeleteMask);
}

/// "Effects" and one line per effect under a layer row, each with its own eye.
fn effect_rows(ui: &mut egui::Ui, idx: usize, style: &LayerStyle, action: &mut Option<Action>) {
    let mut line = |ui: &mut egui::Ui, kind: Option<EffectKind>, label: &str, shown: bool, indent: f32| {
        let (rect, row) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 22.0), Sense::click());
        let color = ui.visuals().text_color();
        let at = Rect::from_center_size(Pos2::new(rect.left() + indent, rect.center().y), Vec2::splat(20.0));
        let eye = ui.interact(at, ui.id().with(("effect_eye", idx, label)), Sense::click());
        draw_icon(ui.painter(), at, Icon::Eye(shown), color);
        ui.painter().text(
            Pos2::new(at.right() + 6.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            egui::FontId::proportional(12.5),
            color,
        );
        if eye.clicked() {
            *action = Some(Action::ToggleEffect(idx, kind));
        } else if row.double_clicked() {
            *action = Some(Action::Style(idx, kind));
        }
    };
    line(ui, None, "Effects", !style.effects_hidden, 60.0);
    for kind in EFFECTS {
        let e = style.effect(kind);
        if e.enabled {
            line(ui, Some(kind), kind.label(), !e.hidden, 76.0);
        }
    }
}
