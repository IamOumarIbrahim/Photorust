//! The Slice tool and the Image Processor window.
use std::path::PathBuf;

use eframe::egui::{self, Color32, Pos2, Rect, Stroke};

use super::{FileDialogKind, PhotoRustApp};

#[derive(Default)]
pub(super) struct Processor {
    pub(super) from: Option<PathBuf>,
    pub(super) to: Option<PathBuf>,
    format: usize,
    max_side: u32,
}

const FORMATS: [&str; 4] = ["jpg", "png", "webp", "tif"];

impl PhotoRustApp {
    pub(super) fn handle_slice(&mut self, response: &egui::Response, painter: &egui::Painter, to_canvas: &dyn Fn(Pos2) -> Pos2, to_screen: &dyn Fn(Pos2) -> Pos2) {
        let line = Stroke::new(1.0_f32, Color32::from_rgb(80, 160, 255));
        let outline = |a: Pos2, b: Pos2| {
            let (a, b) = (to_screen(a), to_screen(b));
            let corners = [a, Pos2::new(b.x, a.y), b, Pos2::new(a.x, b.y), a];
            painter.add(egui::Shape::line(corners.to_vec(), line));
        };
        for (i, &[x0, y0, x1, y1]) in self.engine.slices().iter().enumerate() {
            let a = Pos2::new(x0 as f32, y0 as f32);
            outline(a, Pos2::new(x1 as f32, y1 as f32));
            painter.text(to_screen(a) + egui::vec2(3.0, 2.0), egui::Align2::LEFT_TOP, i + 1, egui::FontId::proportional(12.0), line.color);
        }
        let start = response.ctx.input(|i| i.pointer.press_origin()).map(to_canvas);
        if response.drag_started_by(egui::PointerButton::Primary) {
            self.marquee_start = start;
        }
        if let (Some(a), Some(b)) = (self.marquee_start, response.interact_pointer_pos().map(to_canvas)) {
            let area = Rect::from_two_pos(a, b);
            if response.drag_stopped() {
                self.marquee_start = None;
                let sides = [area.min.x, area.min.y, area.max.x, area.max.y].map(|v| v.round() as i32);
                if let Err(e) = self.engine.add_slice(sides) {
                    self.set_status(e.to_string(), true);
                }
            } else {
                outline(area.min, area.max);
            }
        }
    }

    /// A folder picked for PDF Presentation, slices or the Image Processor.
    pub(super) fn folder_picked(&mut self, kind: FileDialogKind, path: PathBuf) {
        let done = match kind {
            FileDialogKind::Presentation => {
                let target = path.join("Presentation.pdf");
                if target.exists() {
                    self.set_status(format!("{} already exists", target.display()), true);
                    return;
                }
                self.engine.pdf_presentation(&path, &target).map(|()| format!("Saved {}", target.display()))
            }
            FileDialogKind::Slices => self.engine.export_slices(&path).map(|n| format!("Exported {n} slices")),
            FileDialogKind::ProcessFrom | FileDialogKind::ProcessTo => {
                if let Some(p) = &mut self.processor {
                    *(if kind == FileDialogKind::ProcessFrom { &mut p.from } else { &mut p.to }) = Some(path);
                }
                return;
            }
            _ => return,
        };
        match done {
            Ok(message) => self.set_status(message, false),
            Err(e) => self.set_status(e.to_string(), true),
        }
    }

    pub(super) fn render_processor(&mut self, ctx: &egui::Context) {
        let Some(mut p) = self.processor.take() else {
            return;
        };
        let (mut open, mut pick, mut run) = (true, None, false);
        egui::Window::new("Image Processor").open(&mut open).resizable(false).collapsible(false).show(ctx, |ui| {
            let shown = |f: &Option<PathBuf>| f.as_ref().map_or("not chosen".to_string(), |f| f.display().to_string());
            for (label, folder, kind) in [("From folder\u{2026}", &p.from, FileDialogKind::ProcessFrom), ("To folder\u{2026}", &p.to, FileDialogKind::ProcessTo)] {
                ui.horizontal(|ui| {
                    if ui.button(label).clicked() {
                        pick = Some(kind);
                    }
                    ui.label(shown(folder));
                });
            }
            egui::ComboBox::from_label("Format").selected_text(FORMATS[p.format]).show_ui(ui, |ui| {
                for (i, f) in FORMATS.iter().enumerate() {
                    ui.selectable_value(&mut p.format, i, *f);
                }
            });
            ui.add(egui::DragValue::new(&mut p.max_side).range(0..=16384).prefix("Longest side: ").suffix(" px (0 keeps the size)"));
            run = ui.add_enabled(p.from.is_some() && p.to.is_some(), egui::Button::new("Run")).clicked();
        });
        if run && let (Some(from), Some(to)) = (&p.from, &p.to) {
            match self.engine.process_images(from, to, FORMATS[p.format], Some(p.max_side)) {
                Ok((written, skipped)) => self.set_status(format!("Wrote {written} pictures, skipped {skipped}"), false),
                Err(e) => self.set_status(e.to_string(), true),
            }
        }
        if let Some(kind) = pick {
            self.open_native_file_dialog(kind);
        }
        if open {
            self.processor = Some(p);
        }
    }
}
