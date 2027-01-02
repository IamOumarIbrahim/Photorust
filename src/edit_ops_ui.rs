//! The amount dialog for Select > Modify and Edit > Stroke, and their menu entries.
use eframe::egui;

use super::PhotoRustApp;
use crate::edit_ops::{MAX_MODIFY, Modify};

pub(super) struct AmountDialog {
    /// `None` strokes the selection.
    how: Option<Modify>,
    pub(super) by: u32,
}

impl PhotoRustApp {
    pub(super) fn start_amount(&mut self, how: Option<Modify>) {
        if self.engine.active.as_ref().is_some_and(|a| a.selection.is_some()) {
            self.amount_dialog = Some(AmountDialog { how, by: 2 });
        } else {
            self.set_status("Make a selection first", true);
        }
    }

    pub(super) fn render_amount_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.amount_dialog.take() else {
            return;
        };
        let (mut ok, mut cancel) = ctx.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
        let title = d.how.map_or("Stroke", |how| Modify::ALL.iter().find(|m| m.0 == how).map_or("Modify", |m| m.1));
        egui::Modal::new(egui::Id::new("amount_dialog")).show(ctx, |ui| {
            ui.set_width(240.0);
            ui.vertical_centered(|ui| ui.strong(title));
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(if d.how.is_none() { "Width:" } else { "By:" });
                ui.add(egui::DragValue::new(&mut d.by).range(1..=MAX_MODIFY).suffix(" px"));
            });
            if d.how.is_none() {
                ui.label("Painted in the foreground color, centered on the edge.");
            }
            ui.horizontal(|ui| {
                ok |= ui.button("OK").clicked();
                cancel |= ui.button("Cancel").clicked();
            });
        });
        if ok {
            let done = match d.how {
                Some(how) => self.engine.modify_selection(how, d.by),
                None => {
                    let [r, g, b, _] = self.fg_color;
                    self.engine.stroke_selection(d.by, [r, g, b])
                }
            };
            self.report(done);
        } else if !cancel {
            self.amount_dialog = Some(d);
        }
    }

    /// File > Place Embedded: the picture as a new layer, ready to size.
    pub(super) fn place_file(&mut self, path: &std::path::Path) {
        match self.engine.import_image_as_layer(path) {
            Ok(_) => {
                self.force_full_upload = true;
                self.begin_transform();
            }
            Err(e) => self.set_status(e.to_string(), true),
        }
    }

    pub(super) fn start_content_fill(&mut self) {
        if self.fill_rx.is_some() {
            return;
        }
        match self.engine.prepare_fill() {
            Ok(mut job) => {
                let (tx, rx) = std::sync::mpsc::channel();
                std::thread::spawn(move || {
                    let done = job.run().map(|()| job);
                    let _ = tx.send(done);
                });
                self.fill_rx = Some(rx);
            }
            Err(e) => self.set_status(e.to_string(), true),
        }
    }

    /// Applies a finished fill; until then the status says that it is running.
    pub(super) fn poll_fill(&mut self, ctx: &egui::Context) {
        use std::sync::mpsc::TryRecvError;
        let Some(rx) = &self.fill_rx else { return };
        match rx.try_recv() {
            Ok(done) => {
                self.fill_rx = None;
                let applied = done.and_then(|job| self.engine.apply_fill(job));
                if applied.is_ok() {
                    self.set_status("Content-Aware Fill applied", false);
                }
                self.report(applied);
            }
            Err(TryRecvError::Empty) => {
                self.set_status("Content-Aware Fill is running\u{2026}", false);
                ctx.request_repaint_after(std::time::Duration::from_millis(80));
            }
            Err(TryRecvError::Disconnected) => {
                self.fill_rx = None;
                self.set_status("Content-Aware Fill failed", true);
            }
        }
    }

    /// Layer menu entries for masks, adjustment layers, grouping, order and merging.
    pub(super) fn layer_menu_items(&mut self, ui: &mut egui::Ui) {
        let mask = self.engine.active.as_ref().and_then(|a| a.current_layer()).is_some_and(|l| l.mask.is_some());
        let mut done = None;
        ui.menu_button("New Adjustment Layer", |ui| {
            use crate::filters::Filter;
            for f in [Filter::Levels(0, 100, 255), Filter::Curves(crate::filters::CURVE_INPUTS), Filter::HueSaturation(0, 0, 0), Filter::BrightnessContrast(0, 0), Filter::Exposure(0), Filter::ColorBalance(0, 0, 0), Filter::BLACK_WHITE, Filter::PHOTO_FILTER, Filter::Vibrance(0, 0, 0, 0), Filter::Invert] {
                if ui.button(f.label()).clicked() {
                    done = Some(self.engine.add_adjustment_layer(f).map(|_| ()));
                }
            }
        });
        ui.menu_button("Layer Mask", |ui| {
            if ui.add_enabled(!mask, egui::Button::new("Reveal All")).clicked() {
                // With nothing selected the new mask shows everything.
                done = Some(self.engine.deselect().and_then(|()| self.engine.add_mask()));
            }
            let some = self.engine.active.as_ref().is_some_and(|a| a.selection.is_some());
            if ui.add_enabled(!mask && some, egui::Button::new("Reveal Selection")).clicked() {
                done = Some(self.engine.add_mask());
            }
            if ui.add_enabled(mask, egui::Button::new("Delete")).clicked() {
                done = Some(self.engine.delete_mask());
            }
            if ui.add_enabled(mask, egui::Button::new("Invert")).clicked() {
                done = Some(self.engine.invert_mask());
            }
            if ui.add_enabled(mask, egui::Button::new("Enable/Disable")).clicked() {
                done = Some(self.engine.toggle_mask());
            }
        });
        ui.separator();
        if ui.button("Group Layers\tCtrl+G").clicked() {
            done = Some(self.engine.group_active_layer());
        }
        if ui.button("Ungroup Layers\tCtrl+Shift+G").clicked() {
            done = Some(self.engine.ungroup());
        }
        if ui.button("Create/Release Clipping Mask\tCtrl+Alt+G").clicked() {
            done = Some(self.engine.toggle_clipping());
        }
        ui.menu_button("Arrange", |ui| {
            for (label, up, all) in [("Bring to Front", true, true), ("Bring Forward", true, false), ("Send Backward", false, false), ("Send to Back", false, true)] {
                if ui.button(label).clicked() {
                    self.arrange_layer(up, all);
                    ui.close_menu();
                }
            }
        });
        ui.separator();
        if ui.button("Merge Down\tCtrl+E").clicked() {
            done = Some(self.engine.merge_down());
        }
        if ui.button("Merge Visible\tCtrl+Shift+E").clicked() {
            done = Some(self.engine.merge_visible());
        }
        if ui.button("Flatten Image").clicked() {
            done = Some(self.engine.flatten());
        }
        if let Some(done) = done {
            ui.close_menu();
            self.report(done);
        }
    }

    /// Save and Load Selection in the Select menu.
    pub(super) fn channel_menu_items(&mut self, ui: &mut egui::Ui) {
        let some = self.engine.active.as_ref().is_some_and(|a| a.selection.is_some());
        if ui.add_enabled(some, egui::Button::new("Save Selection")).clicked() {
            ui.close_menu();
            let done = self.engine.save_selection(None).map(|_| ());
            self.report(done);
        }
        let names: Vec<String> = self.engine.active.as_ref().map(|a| a.channels.iter().map(|c| c.name.clone()).collect()).unwrap_or_default();
        ui.add_enabled_ui(!names.is_empty(), |ui| {
            ui.menu_button("Load Selection", |ui| {
                for name in &names {
                    if ui.button(name).clicked() {
                        ui.close_menu();
                        self.engine.load_selection(name);
                    }
                }
            });
        });
    }

    /// Crop, Trim and Reveal All in the Image menu.
    pub(super) fn canvas_menu_items(&mut self, ui: &mut egui::Ui) {
        let some = self.engine.active.as_ref().is_some_and(|a| a.selection.is_some());
        if ui.add_enabled(some, egui::Button::new("Crop")).clicked() {
            ui.close_menu();
            let done = self.engine.crop_to_selection();
            self.report(done);
        }
        if ui.button("Trim").clicked() {
            ui.close_menu();
            let done = self.engine.trim();
            self.report(done);
        }
        if ui.button("Reveal All").clicked() {
            ui.close_menu();
            let done = self.engine.reveal_all();
            self.report(done);
        }
    }

    /// Modify, Grow, Similar and Reselect in the Select menu.
    pub(super) fn refine_menu_items(&mut self, ui: &mut egui::Ui) {
        let some = self.engine.active.as_ref().is_some_and(|a| a.selection.is_some());
        let again = self.engine.active.as_ref().is_some_and(|a| a.selection.is_none() && a.deselected.is_some());
        if ui.add_enabled(again, egui::Button::new("Reselect\tCtrl+Shift+D")).clicked() {
            ui.close_menu();
            let done = self.engine.reselect();
            self.report(done);
        }
        ui.menu_button("Modify", |ui| {
            for (how, name) in Modify::ALL {
                if ui.add_enabled(some, egui::Button::new(format!("{name}\u{2026}"))).clicked() {
                    ui.close_menu();
                    self.start_amount(Some(how));
                }
            }
        });
        for (label, similar) in [("Grow", false), ("Similar", true)] {
            if ui.add_enabled(some, egui::Button::new(label)).clicked() {
                ui.close_menu();
                let done = self.engine.grow_selection(similar);
                self.report(done);
            }
        }
    }
}
