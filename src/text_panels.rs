//! The Character, Paragraph, Properties, Channels and History panels, and the Type options.
use eframe::egui::{self, Color32, RichText};

use super::PhotoRustApp;
use crate::canvas::ToolKind;
use crate::selection;
use crate::text;

/// A collapsible block of the Properties panel, open at first.
fn section(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    egui::CollapsingHeader::new(title).default_open(true).show(ui, add);
}

/// One channel: eye, thumbnail and name, with the shortcut at the right.
fn channel_row(ui: &mut egui::Ui, name: &str, keys: &str, thumb: Option<&egui::TextureHandle>, chosen: bool, shown: bool) -> egui::Response {
    let (r, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 36.0), egui::Sense::click());
    let label = format!("{name}  {keys}");
    response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, chosen, &label));
    let visuals = ui.visuals();
    let (text, fill) = (visuals.text_color(), if chosen { visuals.widgets.active.bg_fill } else { visuals.faint_bg_color });
    let p = ui.painter();
    p.rect_filled(r.shrink(1.0), 2.0, fill);
    let eye = egui::pos2(r.left() + 14.0, r.center().y);
    if shown {
        p.circle_stroke(eye, 6.0, egui::Stroke::new(1.2_f32, text));
        p.circle_filled(eye, 2.5, text);
    }
    if let Some(t) = thumb {
        let size = t.size_vec2();
        let size = size * (30.0 / size.y).min(40.0 / size.x);
        let at = egui::Rect::from_center_size(egui::pos2(r.left() + 50.0, r.center().y), size);
        p.image(t.id(), at, egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
    }
    let font = egui::FontId::proportional(13.0);
    p.text(egui::pos2(r.left() + 78.0, r.center().y), egui::Align2::LEFT_CENTER, name, font.clone(), text);
    p.text(egui::pos2(r.right() - 8.0, r.center().y), egui::Align2::RIGHT_CENTER, keys, font, text);
    response
}

impl PhotoRustApp {
    fn family_box(&mut self, ui: &mut egui::Ui, id: &str, width: f32) {
        let now = self.current_style().family;
        egui::ComboBox::from_id_salt((id, "family")).width(width).selected_text(&now).height(320.0).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show_ui(ui, |ui| {
            ui.add(egui::TextEdit::singleline(&mut self.font_search.0).hint_text("Search fonts"));
            ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(96.0);
                for (i, class) in text::FONT_CLASSES.iter().enumerate() {
                    ui.selectable_value(&mut self.font_search.1, i, *class);
                }
            });
            ui.vertical(|ui| {
            ui.set_min_width(190.0);
            let (search, class) = &self.font_search;
            let names: Vec<&String> = text::families().iter().filter(|n| text::font_matches(n, search, *class)).collect();
            let row = ui.spacing().interact_size.y;
            egui::ScrollArea::vertical().show_rows(ui, row, names.len(), |ui, range| {
                for name in &names[range] {
                    if ui.selectable_label(**name == now, name.as_str()).clicked() {
                        self.style_type(|s| s.family.clone_from(*name));
                    }
                }
            });
            });
            });
        });
    }

    pub(super) fn size_and_color(&mut self, ui: &mut egui::Ui) {
        let style = self.current_style();
        let mut size = style.size;
        if ui.add(egui::DragValue::new(&mut size).range(1.0..=1296.0).suffix(" px")).on_hover_text("Size").changed() {
            self.style_type(|s| s.size = size);
        }
        let mut color = style.color;
        if ui.color_edit_button_srgba_unmultiplied(&mut color).on_hover_text("Color").changed() {
            self.style_type(|s| s.color = color);
        }
    }

    pub(super) fn face_toggles(&mut self, ui: &mut egui::Ui) {
        let s = self.current_style();
        let toggle = |ui: &mut egui::Ui, on: bool, label: RichText, tip: &str| {
            ui.selectable_label(on, label).on_hover_text(tip).clicked()
        };
        if toggle(ui, s.bold, RichText::new(" B ").strong(), "Bold (Ctrl+B)") {
            self.style_type(|c| c.bold = !s.bold);
        }
        if toggle(ui, s.italic, RichText::new(" I ").italics(), "Italic (Ctrl+I)") {
            self.style_type(|c| c.italic = !s.italic);
        }
        if toggle(ui, s.underline, RichText::new(" U ").underline(), "Underline") {
            self.style_type(|c| c.underline = !s.underline);
        }
        if toggle(ui, s.strike, RichText::new(" S ").strikethrough(), "Strikethrough") {
            self.style_type(|c| c.strike = !s.strike);
        }
    }

    pub(super) fn type_options(&mut self, ui: &mut egui::Ui) {
        self.family_box(ui, "options", 180.0);
        self.face_toggles(ui);
        self.size_and_color(ui);
        self.align_buttons(ui);
        if self.text_session.is_some() {
            if ui.button("Done (Esc)").clicked() {
                self.finish_type();
            }
        } else {
            ui.label(RichText::new("Click the picture to type").weak());
        }
    }

    pub(super) fn render_character_panel(&mut self, ui: &mut egui::Ui) {
        self.family_box(ui, "panel", ui.available_width() - 12.0);
        ui.horizontal(|ui| self.face_toggles(ui));
        ui.horizontal(|ui| self.size_and_color(ui));
        let style = self.current_style();
        let (align, leading) = self.current_paragraph();
        egui::Grid::new("character_grid").num_columns(4).show(ui, |ui| {
            let mut auto = leading.unwrap_or(style.size * 1.2);
            ui.label("Leading");
            if ui.add(egui::DragValue::new(&mut auto).range(0.0..=2000.0)).changed() {
                self.style_paragraph(align, Some(auto));
            }
            let mut tracking = style.tracking;
            ui.label("Tracking");
            if ui.add(egui::DragValue::new(&mut tracking).range(-500.0..=1000.0)).changed() {
                self.style_type(|s| s.tracking = tracking);
            }
            ui.end_row();
            let mut tall = style.v_scale * 100.0;
            ui.label("Height");
            if ui.add(egui::DragValue::new(&mut tall).range(1.0..=1000.0).suffix("%")).changed() {
                self.style_type(|s| s.v_scale = tall / 100.0);
            }
            let mut wide = style.h_scale * 100.0;
            ui.label("Width");
            if ui.add(egui::DragValue::new(&mut wide).range(1.0..=1000.0).suffix("%")).changed() {
                self.style_type(|s| s.h_scale = wide / 100.0);
            }
            ui.end_row();
            let mut shift = style.baseline_shift;
            ui.label("Baseline");
            if ui.add(egui::DragValue::new(&mut shift).range(-1000.0..=1000.0)).changed() {
                self.style_type(|s| s.baseline_shift = shift);
            }
            let mut kerning = style.kerning;
            ui.label("Kerning");
            if ui.add(egui::DragValue::new(&mut kerning).range(-500.0..=1000.0)).changed() {
                self.style_type(|s| s.kerning = kerning);
            }
            ui.end_row();
        });
        ui.horizontal_wrapped(|ui| {
            let (mut bold, mut italic, mut caps) = (style.faux_bold, style.faux_italic, style.all_caps);
            if ui.checkbox(&mut bold, "Faux Bold").changed() {
                self.style_type(|s| s.faux_bold = bold);
            }
            if ui.checkbox(&mut italic, "Faux Italic").changed() {
                self.style_type(|s| s.faux_italic = italic);
            }
            if ui.checkbox(&mut caps, "All Caps").changed() {
                self.style_type(|s| s.all_caps = caps);
            }
        });
    }

    fn align_buttons(&mut self, ui: &mut egui::Ui) {
        let (align, leading) = self.current_paragraph();
        for (value, name) in [(0, "Left"), (1, "Center"), (2, "Right")] {
            if ui.selectable_label(align == value, name).clicked() {
                self.style_paragraph(value, leading);
            }
        }
    }

    pub(super) fn render_paragraph_panel(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| self.align_buttons(ui));
        let (align, leading) = self.current_paragraph();
        let mut auto = leading.is_none();
        if ui.checkbox(&mut auto, "Auto line spacing").changed() {
            let size = self.current_style().size;
            self.style_paragraph(align, (!auto).then_some(size * 1.2));
        }
    }

    pub(super) fn render_properties_panel(&mut self, ui: &mut egui::Ui) {
        self.mask_properties(ui);
        if self.adjustment_properties(ui) {
            return;
        }
        let Some(layer) = self.engine.active.as_ref().and_then(|a| a.current_layer()) else {
            return;
        };
        let (x0, y0, x1, y1) = layer.content_bounds();
        let typed = layer.text.is_some();
        let movable = !typed && !layer.pixels_locked();
        ui.strong(if typed { "Type Layer" } else if layer.background { "Background" } else { "Pixel Layer" });
        let (mut x, mut y) = (x0 as i32, y0 as i32);
        let (mut w, mut h) = ((x1 - x0) as u32, (y1 - y0) as u32);
        let mut changed = false;
        let mut done = Ok(());
        section(ui, "Transform", |ui| {
            // Applied when the drag or typing ends, so one change is one History step.
            let mut field = |ui: &mut egui::Ui, value: egui::DragValue<'_>| {
                changed |= ui.add(value.suffix(" px").update_while_editing(false)).changed();
            };
            egui::Grid::new("layer_box").num_columns(4).show(ui, |ui| {
                ui.label("W");
                field(ui, egui::DragValue::new(&mut w).range(1..=30_000));
                ui.label("X");
                field(ui, egui::DragValue::new(&mut x));
                ui.end_row();
                ui.label("H");
                field(ui, egui::DragValue::new(&mut h).range(1..=30_000));
                ui.label("Y");
                field(ui, egui::DragValue::new(&mut y));
                ui.end_row();
            });
            ui.horizontal_wrapped(|ui| {
                if movable {
                    ui.label("Angle");
                    ui.add(egui::DragValue::new(&mut self.layer_angle).range(-180.0..=180.0).suffix("°"));
                    if ui.button("Rotate").clicked() {
                        done = self.engine.rotate_layer_by(self.layer_angle);
                        self.force_full_upload = true;
                    }
                }
                if ui.button("Flip Horizontal").clicked() {
                    done = self.engine.flip_active_layer_horizontal();
                    self.force_full_upload = true;
                }
                if ui.button("Flip Vertical").clicked() {
                    done = self.engine.flip_active_layer_vertical();
                    self.force_full_upload = true;
                }
            });
        });
        if changed {
            done = self.engine.set_layer_box(x, y, w, h);
            self.force_full_upload = true;
        }
        section(ui, "Align and Distribute", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("Align");
                let sides = [("Left", Some(0.0), None), ("Center", Some(0.5), None), ("Right", Some(1.0), None), ("Top", None, Some(0.0)), ("Middle", None, Some(0.5)), ("Bottom", None, Some(1.0))];
                for (name, across, down) in sides {
                    if ui.button(name).clicked() {
                        done = self.engine.align_active_layer(across, down);
                        self.force_full_upload = true;
                    }
                }
            });
        });
        if movable {
            section(ui, "Quick Actions", |ui| {
                let size = egui::vec2(ui.available_width(), 24.0);
                if ui.add_sized(size, egui::Button::new("Remove Background")).clicked() {
                    self.select_subject(true);
                }
                if ui.add_sized(size, egui::Button::new("Select the Subject")).clicked() {
                    self.select_subject(false);
                }
            });
        }
        if let Err(e) = done {
            self.set_status(e.to_string(), true);
        }
        if typed {
            if ui.button("Character settings").clicked() {
                self.tool = ToolKind::Type;
                self.show_panel(super::workspace::Panel::Character);
            }
            if ui.button("Rasterize Type").clicked() {
                self.finish_type();
                self.engine.rasterize_type();
            }
        } else if ui.button("Remove Background").clicked() {
            self.select_subject(true);
        }
    }

    /// Small gray pictures: red, green, blue, then each saved channel.
    fn channel_thumbnails(&mut self, ctx: &egui::Context) -> Vec<egui::TextureHandle> {
        let Some(active) = self.engine.active.as_mut() else {
            return Vec::new();
        };
        let key = (active.meta.id.clone(), active.history_len().0, active.channels.len());
        if self.channel_thumbs.0 == key {
            return self.channel_thumbs.1.clone();
        }
        let (w, h) = (active.meta.width as usize, active.meta.height as usize);
        let k = 32.0 / w.max(h) as f32;
        let (tw, th) = (((w as f32 * k) as usize).max(1), ((h as f32 * k) as usize).max(1));
        let picture = active.composite().to_vec();
        let thumb = |name: String, value: &dyn Fn(usize, usize) -> u8| {
            let mut image = egui::ColorImage::new([tw, th], Color32::BLACK);
            for (i, pixel) in image.pixels.iter_mut().enumerate() {
                *pixel = Color32::from_gray(value((i % tw) * w / tw, (i / tw) * h / th));
            }
            ctx.load_texture(name, image, egui::TextureOptions::LINEAR)
        };
        let mut out: Vec<_> = (0..3).map(|c| thumb(format!("channel-{c}"), &|x, y| picture[(y * w + x) * 4 + c])).collect();
        for channel in &active.channels {
            let mask = channel.mask.as_ref();
            out.push(thumb(channel.name.clone(), &|x, y| mask.map_or(0, |m| m.coverage(x as i32, y as i32))));
        }
        self.channel_thumbs = (key, out.clone());
        out
    }

    /// Saved selections below the colour channels.
    fn alpha_rows(&mut self, ui: &mut egui::Ui, thumbs: &[egui::TextureHandle]) {
        for (i, name) in self.engine.channel_names().into_iter().enumerate() {
            ui.horizontal(|ui| {
                if let Some(t) = thumbs.get(3 + i) {
                    ui.image((t.id(), t.size_vec2()));
                }
                let view = super::View::Alpha(i);
                if ui.selectable_label(self.view == view, &name).clicked() {
                    if ui.input(|i| i.modifiers.command) {
                        self.engine.load_selection(&name);
                    } else {
                        self.show_view(view);
                    }
                }
                if ui.small_button("×").on_hover_text("Delete channel").clicked() {
                    self.engine.delete_channel(&name);
                    self.show_view(super::View::Picture);
                }
            });
        }
        let some = self.engine.active.as_ref().is_some_and(|a| a.selection.is_some());
        if ui.add_enabled(some, egui::Button::new("Save Selection")).clicked() {
            let saved = self.engine.save_selection(None).map(|_| ());
            self.report(saved);
        }
    }

    /// Clicking a channel loads it as the selection, as Ctrl+click does in Photoshop.
    pub(super) fn render_channels_panel(&mut self, ui: &mut egui::Ui) {
        let rows = [("RGB", "Ctrl+2", None), ("Red", "Ctrl+3", Some(0)), ("Green", "Ctrl+4", Some(1)), ("Blue", "Ctrl+5", Some(2))];
        let thumbs = self.channel_thumbnails(ui.ctx());
        for (name, keys, channel) in rows {
            let view = channel.map_or(super::View::Picture, super::View::Channel);
            let shown = self.view == view || self.view == super::View::Picture;
            let response = channel_row(ui, name, keys, channel.and_then(|c| thumbs.get(c)), self.view == view, shown);
            if !response.on_hover_text("Click to view, Ctrl+click to select").clicked() {
                continue;
            }
            if !ui.input(|i| i.modifiers.command) {
                self.show_view(view);
            } else if let Some(channel) = channel
                && let Some(active) = self.engine.active.as_mut()
            {
                let size = (active.meta.width as usize, active.meta.height as usize);
                let mask: Vec<u8> = active.composite().chunks_exact(4).map(|p| (u16::from(p[channel]) * u16::from(p[3]) / 255) as u8).collect();
                active.selection = selection::from_mask(&mask, size.0, size.1);
            }
        }
        self.alpha_rows(ui, &thumbs);
    }

    /// The document's thumbnail and name, then the snapshots.
    fn snapshot_rows(&mut self, ui: &mut egui::Ui) {
        let Some(active) = self.engine.active.as_ref() else {
            return;
        };
        let (names, title) = (active.snapshot_names(), active.meta.name.clone());
        let size = egui::vec2(active.meta.width as f32, active.meta.height as f32);
        ui.horizontal(|ui| {
            if let Some(texture) = &self.canvas_texture {
                ui.image((texture.id(), size * (40.0 / size.x.max(size.y))));
            }
            ui.label(RichText::new(title).strong());
        });
        for name in names {
            ui.horizontal(|ui| {
                if ui.button(&name).clicked() {
                    self.finish_type();
                    self.engine.restore_snapshot(&name);
                    self.force_full_upload = true;
                }
                if ui.small_button("×").on_hover_text("Delete snapshot").clicked() {
                    self.engine.delete_snapshot(&name);
                }
            });
        }
        if ui.button("New Snapshot").clicked() {
            self.finish_type();
            let taken = self.engine.take_snapshot().map(|_| ());
            self.report(taken);
        }
        ui.separator();
    }

    pub(super) fn render_history_panel(&mut self, ui: &mut egui::Ui) {
        let Some(((done, undone), names)) = self.engine.active.as_ref().map(|a| (a.history_len(), a.history_names())) else {
            return;
        };
        self.snapshot_rows(ui);
        let mut go = None;
        for step in 0..=done + undone {
            let name = if step == 0 { "Open" } else { names[step - 1] };
            // Two steps can share a name, so the row number keeps them apart.
            if ui.push_id(step, |ui| ui.selectable_label(step == done, name)).inner.clicked() {
                go = Some(step);
            }
        }
        if let Some(step) = go {
            self.finish_type();
            for _ in step..done {
                self.engine.undo();
            }
            for _ in done..step {
                self.engine.redo();
            }
            self.force_full_upload = true;
        }
    }
}
