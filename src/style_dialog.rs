//! The Layer Style dialog, laid out after `docs/UI/69-layer-style-dialog-21m45s.jpg`.

use eframe::egui::{
    self, Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Shape, Stroke, StrokeKind, Vec2,
};

use super::PhotoRustApp;
use crate::style::{BlendIfChannel, BlendMode, EffectKind, LayerStyle, StrokePosition};

const BODY: Color32 = Color32::from_rgb(83, 83, 83);
const FIELD: Color32 = Color32::from_rgb(69, 69, 69);
const LINE: Color32 = Color32::from_rgb(104, 104, 104);
const SELECTED: Color32 = Color32::from_rgb(76, 97, 120);
const TEXT: Color32 = Color32::from_rgb(235, 235, 235);
const ROW_H: f32 = 29.5;
const LIST_W: f32 = 254.0;
const PAGE_W: f32 = 430.0;
const HEIGHT: f32 = 540.0;

/// Rows of the left list. `None` is a style that Photorust cannot draw yet: greyed out.
const ROWS: [(&str, Option<EffectKind>); 13] = [
    ("Bevel & Emboss", None),
    ("Contour", None),
    ("Texture", None),
    ("Stroke", Some(EffectKind::Stroke)),
    ("Inner Shadow", Some(EffectKind::InnerShadow)),
    ("Inner Glow", Some(EffectKind::InnerGlow)),
    ("Satin", None),
    ("Color Overlay", Some(EffectKind::ColorOverlay)),
    ("Gradient Overlay", None),
    ("Pattern Overlay", None),
    ("Outer Glow", Some(EffectKind::OuterGlow)),
    ("Drop Shadow", Some(EffectKind::DropShadow)),
    ("", None),
];

/// What the dialog edits. The layer holds the draft only while Preview is on.
pub(super) struct StyleEditor {
    idx: usize,
    original: (String, f32, LayerStyle),
    pub(super) name: String,
    pub(super) opacity: f32,
    pub(super) style: LayerStyle,
    pub(super) preview: bool,
    /// `None` shows Blending Options.
    page: Option<EffectKind>,
    /// Top-left corner; the title bar drags it.
    pos: Option<Pos2>,
}

impl StyleEditor {
    #[cfg(test)]
    pub(super) fn position(&self) -> Option<Pos2> {
        self.pos
    }
}

impl PhotoRustApp {
    pub(super) fn open_style_editor(&mut self, idx: usize) {
        self.engine.commit_live_preview();
        self.engine.set_active_layer(idx);
        let Some(layer) = self.engine.active.as_ref().and_then(|a| a.layers.get(idx)) else {
            return;
        };
        if layer.locked {
            self.set_status("The layer is locked. Unlock it to edit its style.", true);
            return;
        }
        let original = (layer.name.clone(), layer.opacity, layer.style.clone());
        self.style_editor = Some(StyleEditor {
            idx,
            name: original.0.clone(),
            opacity: original.1,
            style: original.2.clone(),
            original,
            preview: true,
            page: None,
            pos: None,
        });
    }

    /// Opens the dialog on one effect's page, turning that effect on.
    pub(super) fn open_style_editor_at(&mut self, idx: usize, page: Option<EffectKind>) {
        self.open_style_editor(idx);
        if let (Some(ed), Some(kind)) = (self.style_editor.as_mut(), page) {
            ed.style.effect_mut(kind).enabled = true;
            ed.page = Some(kind);
        }
    }

    /// Writes opacity and style to the edited layer and redraws the canvas if they changed.
    fn show_on_layer(&mut self, idx: usize, opacity: f32, style: &LayerStyle) {
        let Some(active) = self.engine.active.as_mut() else {
            return;
        };
        let Some(layer) = active.layers.get_mut(idx) else {
            return;
        };
        if layer.opacity != opacity || layer.style != *style {
            layer.opacity = opacity;
            layer.style = style.clone();
            active.composite_dirty = true;
            self.force_full_upload = true;
        }
    }

    /// Closes the dialog. `keep` records the draft as one undo step.
    pub(super) fn close_style_editor(&mut self, keep: bool) {
        let Some(ed) = self.style_editor.take() else {
            return;
        };
        let (old_name, old_opacity, old_style) = ed.original;
        self.show_on_layer(ed.idx, old_opacity, &old_style);
        let name = match ed.name.trim() {
            "" => old_name.clone(),
            n => n.to_string(),
        };
        if keep && (name != old_name || ed.opacity != old_opacity || ed.style != old_style) {
            self.engine.push_undo_snapshot("Layer Style");
            self.show_on_layer(ed.idx, ed.opacity, &ed.style);
            if let Some(active) = self.engine.active.as_mut() {
                active.layers[ed.idx].name = name;
                active.dirty = true;
            }
        }
    }

    pub(super) fn render_style_editor(&mut self, ctx: &egui::Context) {
        let Some(mut ed) = self.style_editor.take() else {
            return;
        };
        let mut done = None;
        let area = egui::Area::new(egui::Id::new("layer_style"))
            .order(egui::Order::Foreground)
            .current_pos(*ed.pos.get_or_insert(ctx.screen_rect().center() - Vec2::new(420.0, 320.0)));
        let frame = egui::Frame::new()
            .fill(BODY)
            .stroke(Stroke::new(1.0_f32, Color32::from_gray(30)))
            .corner_radius(10.0)
            .shadow(ctx.style().visuals.window_shadow);
        egui::Modal::new(egui::Id::new("layer_style"))
            .area(area)
            .backdrop_color(Color32::TRANSPARENT)
            .frame(frame)
            .show(ctx, |ui| {
                theme(ui);
                let width = LIST_W + PAGE_W + 150.0;
                let (bar, grip) = ui.allocate_exact_size(Vec2::new(width, 34.0), Sense::drag());
                if let Some(pos) = ed.pos.as_mut() {
                    *pos += grip.drag_delta();
                }
                ui.painter().rect_filled(
                    bar,
                    egui::CornerRadius { nw: 10, ne: 10, sw: 0, se: 0 },
                    Color32::from_gray(215),
                );
                ui.painter().text(
                    bar.center(),
                    Align2::CENTER_CENTER,
                    "Layer Style",
                    FontId::proportional(15.0),
                    Color32::from_gray(35),
                );
                egui::Frame::new().inner_margin(12.0).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Name:");
                        ui.add(egui::TextEdit::singleline(&mut ed.name).desired_width(248.0));
                    });
                    ui.add_space(6.0);
                    ui.horizontal_top(|ui| {
                        style_list(ui, &mut ed);
                        ui.vertical(|ui| {
                            ui.set_width(PAGE_W);
                            ui.set_min_height(HEIGHT);
                            match ed.page {
                                None => blending_page(ui, &mut ed),
                                Some(kind) => effect_page(ui, kind, &mut ed.style),
                            }
                        });
                        ui.vertical(|ui| {
                            let button = |text: &str| egui::Button::new(text).min_size(Vec2::new(104.0, 28.0));
                            if ui.add(button("OK")).clicked() {
                                done = Some(true);
                            }
                            if ui.add(button("Cancel")).clicked() {
                                done = Some(false);
                            }
                            ui.add_space(8.0);
                            ui.checkbox(&mut ed.preview, "Preview");
                        });
                    });
                });
            });
        // Enter in a text field only leaves the field.
        let typing = ctx.wants_keyboard_input();
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            done = Some(false);
        } else if !typing && ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
            done = Some(true);
        }

        let (opacity, style) = if ed.preview {
            (ed.opacity, ed.style.clone())
        } else {
            (ed.original.1, ed.original.2.clone())
        };
        self.show_on_layer(ed.idx, opacity, &style);
        self.style_editor = Some(ed);
        if let Some(keep) = done {
            self.close_style_editor(keep);
        }
        ctx.request_repaint();
    }
}

fn theme(ui: &mut egui::Ui) {
    let v = ui.visuals_mut();
    v.override_text_color = Some(TEXT);
    v.extreme_bg_color = FIELD;
    v.selection.bg_fill = SELECTED;
    v.widgets.inactive.bg_fill = FIELD;
    v.widgets.inactive.weak_bg_fill = FIELD;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, LINE);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, LINE);
    ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
    ui.spacing_mut().slider_width = 112.0;
}

/// One row of the left list. Returns the checkbox and row responses.
fn list_row(
    ui: &mut egui::Ui,
    label: &str,
    check: Option<&mut bool>,
    indent: f32,
    selected: bool,
    enabled: bool,
) -> egui::Response {
    let (rect, row) = ui.allocate_exact_size(Vec2::new(LIST_W, ROW_H), Sense::click());
    if selected {
        ui.painter().rect_filled(rect, 0.0, SELECTED);
    }
    ui.painter().hline(rect.x_range(), rect.bottom(), Stroke::new(1.0_f32, LINE));
    let color = if enabled { TEXT } else { Color32::from_gray(140) };
    let mut x = rect.left() + 6.0 + indent;
    if let Some(on) = check {
        let b = Rect::from_min_size(Pos2::new(x, rect.center().y - 8.0), Vec2::splat(16.0));
        let hit = ui.interact(b, ui.id().with(("style_check", label)), Sense::click());
        if enabled && hit.clicked() {
            *on = !*on;
        }
        ui.painter().rect_stroke(b, 3.0, Stroke::new(1.0_f32, color), StrokeKind::Inside);
        if *on {
            let at = |dx: f32, dy: f32| b.min + Vec2::new(dx, dy);
            ui.painter().add(Shape::line(
                vec![at(3.0, 8.0), at(7.0, 12.0), at(13.0, 4.0)],
                Stroke::new(2.0_f32, color),
            ));
        }
        x += 24.0;
    }
    ui.painter().text(
        Pos2::new(x, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(14.0),
        color,
    );
    // Stacking several copies of one effect is not available yet, so the "+" is grey.
    if matches!(label, "Stroke" | "Inner Shadow" | "Color Overlay" | "Gradient Overlay" | "Drop Shadow") {
        let b = Rect::from_center_size(Pos2::new(rect.right() - 16.0, rect.center().y), Vec2::splat(16.0));
        let grey = Stroke::new(1.0_f32, Color32::from_gray(140));
        ui.painter().rect_stroke(b, 2.0, grey, StrokeKind::Inside);
        ui.painter().hline(b.x_range().shrink(4.0), b.center().y, grey);
        ui.painter().vline(b.center().x, b.y_range().shrink(4.0), grey);
    }
    row
}

fn style_list(ui: &mut egui::Ui, ed: &mut StyleEditor) {
    egui::Frame::new().stroke(Stroke::new(1.0_f32, LINE)).show(ui, |ui| {
        ui.vertical(|ui| {
            ui.set_width(LIST_W);
            ui.spacing_mut().item_spacing.y = 0.0;
            list_row(ui, "Styles", None, 0.0, false, false)
                .on_hover_text("Style presets are not available yet");
            if list_row(ui, "Blending Options", None, 0.0, ed.page.is_none(), true).clicked() {
                ed.page = None;
            }
            for (label, kind) in ROWS.into_iter().filter(|r| !r.0.is_empty()) {
                let indent = if matches!(label, "Contour" | "Texture") { 11.0 } else { 0.0 };
                let Some(kind) = kind else {
                    let mut off = false;
                    list_row(ui, label, Some(&mut off), indent, false, false)
                        .on_hover_text("Not available yet");
                    continue;
                };
                let effect = ed.style.effect_mut(kind);
                let was = effect.enabled;
                let row = list_row(ui, label, Some(&mut effect.enabled), indent, ed.page == Some(kind), true);
                // Clicking the name turns the effect on and shows its settings.
                if row.clicked() {
                    effect.enabled = true;
                }
                if row.clicked() || (effect.enabled && !was) {
                    ed.page = Some(kind);
                }
            }
            ui.add_space((HEIGHT - ui.min_rect().height() - 30.0).max(0.0));
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                for icon in ["fx", "⬆", "⬇"] {
                    ui.add_enabled(false, egui::Button::new(icon).frame(false));
                }
                ui.add_space(LIST_W - 130.0);
                ui.add_enabled(false, egui::Button::new("🗑").frame(false));
            });
        });
    });
}

/// A titled box, like the groups of the reference dialog.
fn group(ui: &mut egui::Ui, title: &str, content: impl FnOnce(&mut egui::Ui)) {
    ui.label(RichText::new(title).strong());
    egui::Frame::new()
        .stroke(Stroke::new(1.0_f32, LINE))
        .corner_radius(3.0)
        .inner_margin(10.0)
        .show(ui, |ui| {
            ui.set_width(PAGE_W - 24.0);
            content(ui);
        });
}

/// Right-aligned label column followed by the control.
fn field(ui: &mut egui::Ui, label: &str, content: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(126.0, 22.0), Sense::hover());
        ui.painter().text(
            rect.right_center(),
            Align2::RIGHT_CENTER,
            label,
            FontId::proportional(14.0),
            TEXT,
        );
        content(ui);
    });
}

/// Slider and number box over `value * scale`.
fn amount(ui: &mut egui::Ui, label: &str, value: &mut f32, scale: f32, max: f32, unit: &str) {
    field(ui, label, |ui| {
        let mut shown = *value * scale;
        let slider = ui.add(egui::Slider::new(&mut shown, 0.0..=max).show_value(false));
        let number = ui.add(egui::DragValue::new(&mut shown).range(0.0..=max).max_decimals(0));
        ui.label(unit);
        if slider.changed() || number.changed() {
            *value = shown.round() / scale;
        }
    });
}

fn blend_combo(ui: &mut egui::Ui, mode: &mut BlendMode) {
    field(ui, "Blend Mode:", |ui| {
        egui::ComboBox::from_id_salt("style_blend")
            .width(144.0)
            .selected_text(mode.label())
            .show_ui(ui, |ui| {
                for m in BlendMode::ALL {
                    ui.selectable_value(mode, m, m.label());
                }
            });
    });
}

/// A checkbox that is shown for layout but has no function yet.
fn unavailable(ui: &mut egui::Ui, on: bool, label: &str) {
    field(ui, "", |ui| {
        let mut on = on;
        ui.add_enabled(false, egui::Checkbox::new(&mut on, label))
            .on_disabled_hover_text("Not available yet");
    });
}

/// Gradient with a black and a white handle. Neither handle can pass the other.
fn range_slider(ui: &mut egui::Ui, title: &str, range: &mut [u8; 2]) {
    ui.horizontal(|ui| {
        ui.add_space(20.0);
        ui.label(title);
        ui.add_space(16.0);
        ui.label(range[0].to_string());
        ui.add_space(48.0);
        ui.label(range[1].to_string());
    });
    let (rect, response) = ui.allocate_exact_size(Vec2::new(302.0, 30.0), Sense::click_and_drag());
    let bar = Rect::from_min_size(rect.min + Vec2::new(23.0, 0.0), Vec2::new(256.0, 14.0));
    for v in 0..=255u8 {
        let x = bar.left() + f32::from(v);
        ui.painter().rect_filled(
            Rect::from_x_y_ranges(x..=x + 1.0, bar.y_range()),
            0.0,
            Color32::from_gray(v),
        );
    }
    let which = response.id.with("handle");
    if let Some(p) = response.interact_pointer_pos() {
        let v = (p.x - bar.left()).round().clamp(0.0, 255.0) as u8;
        let nearest = usize::from(v.abs_diff(range[1]) < v.abs_diff(range[0]));
        let pressed = response.drag_started() || response.clicked();
        let i = ui.memory_mut(|m| {
            if pressed {
                m.data.insert_temp(which, nearest);
            }
            m.data.get_temp(which).unwrap_or(nearest)
        });
        range[i] = if i == 0 { v.min(range[1]) } else { v.max(range[0]) };
    }
    for (v, fill) in [(range[0], Color32::from_gray(40)), (range[1], Color32::WHITE)] {
        let tip = Pos2::new(bar.left() + f32::from(v), bar.bottom() + 1.0);
        ui.painter().add(Shape::convex_polygon(
            vec![tip, tip + Vec2::new(7.0, 12.0), tip + Vec2::new(-7.0, 12.0)],
            fill,
            Stroke::new(1.0_f32, Color32::from_gray(190)),
        ));
    }
}

fn blending_page(ui: &mut egui::Ui, ed: &mut StyleEditor) {
    ui.label(RichText::new("Blending Options").strong());
    let s = &mut ed.style;
    group(ui, "General Blending", |ui| {
        blend_combo(ui, &mut s.blend);
        amount(ui, "Opacity:", &mut ed.opacity, 100.0, 100.0, "%");
    });
    group(ui, "Advanced Blending", |ui| {
        amount(ui, "Fill Opacity:", &mut s.fill_opacity, 100.0, 100.0, "%");
        field(ui, "Channels:", |ui| {
            for (on, name) in s.channels.iter_mut().zip(["R", "G", "B"]) {
                ui.checkbox(on, name);
            }
        });
        field(ui, "Knockout:", |ui| {
            ui.add_enabled(false, egui::Button::new("None        ⏷"))
                .on_disabled_hover_text("Not available yet");
        });
        unavailable(ui, false, "Blend Interior Effects as Group");
        unavailable(ui, true, "Blend Clipped Layers as Group");
        unavailable(ui, true, "Transparency Shapes Layer");
        unavailable(ui, false, "Layer Mask Hides Effects");
        unavailable(ui, false, "Vector Mask Hides Effects");
    });
    egui::Frame::new()
        .stroke(Stroke::new(1.0_f32, LINE))
        .corner_radius(3.0)
        .inner_margin(10.0)
        .show(ui, |ui| {
            ui.set_width(PAGE_W - 24.0);
            ui.horizontal(|ui| {
                ui.label("Blend If:");
                egui::ComboBox::from_id_salt("blend_if")
                    .width(110.0)
                    .selected_text(s.blend_if.label())
                    .show_ui(ui, |ui| {
                        for c in BlendIfChannel::ALL {
                            ui.selectable_value(&mut s.blend_if, c, c.label());
                        }
                    });
            });
            range_slider(ui, "Current Layer:", &mut s.this_range);
            range_slider(ui, "Underlying Layer:", &mut s.under_range);
        });
}

fn effect_page(ui: &mut egui::Ui, kind: EffectKind, style: &mut LayerStyle) {
    ui.label(RichText::new(kind.label()).strong());
    let e = style.effect_mut(kind);
    group(ui, "Settings", |ui| {
        use EffectKind::*;
        if kind == Stroke {
            amount(ui, "Size:", &mut e.size, 1.0, 250.0, "px");
            field(ui, "Position:", |ui| {
                egui::ComboBox::from_id_salt("stroke_position")
                    .selected_text(e.position.label())
                    .show_ui(ui, |ui| {
                        for p in StrokePosition::ALL {
                            ui.selectable_value(&mut e.position, p, p.label());
                        }
                    });
            });
        }
        blend_combo(ui, &mut e.blend);
        amount(ui, "Opacity:", &mut e.opacity, 100.0, 100.0, "%");
        field(ui, "Color:", |ui| {
            ui.color_edit_button_srgb(&mut e.color);
        });
        if matches!(kind, DropShadow | InnerShadow) {
            field(ui, "Angle:", |ui| {
                ui.add(egui::DragValue::new(&mut e.angle).range(-180.0..=180.0).suffix("°"));
            });
            amount(ui, "Distance:", &mut e.distance, 1.0, 250.0, "px");
        }
        if matches!(kind, DropShadow | InnerShadow | OuterGlow | InnerGlow) {
            let spread = if matches!(kind, DropShadow | OuterGlow) { "Spread:" } else { "Choke:" };
            amount(ui, spread, &mut e.spread, 100.0, 100.0, "%");
            amount(ui, "Size:", &mut e.size, 1.0, 250.0, "px");
        }
    });
}
