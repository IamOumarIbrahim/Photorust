//! The Search box (Ctrl+F): finds a tool or command by name and runs it.
use eframe::egui;

use super::PhotoRustApp;
use crate::canvas::ToolKind;
use crate::filters::Filter;

#[derive(Default)]
pub(super) struct Search {
    query: String,
}

#[derive(Clone, Copy)]
enum Run {
    Tool(ToolKind),
    Filter(Filter),
    Fade,
    FreeTransform,
    ExportAs,
    ImageSize,
    CanvasSize,
    SelectSubject,
    RemoveBackground,
    Preferences,
    NewLayer,
}

const ENTRIES: &[(&str, Run)] = &[
    ("Move Tool", Run::Tool(ToolKind::Move)),
    ("Brush Tool", Run::Tool(ToolKind::Brush)),
    ("Eraser Tool", Run::Tool(ToolKind::Eraser)),
    ("Crop Tool", Run::Tool(ToolKind::Crop)),
    ("Perspective Crop Tool", Run::Tool(ToolKind::PerspectiveCrop)),
    ("Slice Tool", Run::Tool(ToolKind::Slice)),
    ("Lasso Tool", Run::Tool(ToolKind::Lasso)),
    ("Magic Wand Tool", Run::Tool(ToolKind::MagicWand)),
    ("Quick Selection Tool", Run::Tool(ToolKind::QuickSelect)),
    ("Object Selection Tool", Run::Tool(ToolKind::ObjectSelect)),
    ("Clone Stamp Tool", Run::Tool(ToolKind::CloneStamp)),
    ("Gradient Tool", Run::Tool(ToolKind::Gradient)),
    ("Type Tool", Run::Tool(ToolKind::Type)),
    ("Eyedropper Tool", Run::Tool(ToolKind::Eyedropper)),
    ("Zoom Tool", Run::Tool(ToolKind::Zoom)),
    ("Rotate View Tool", Run::Tool(ToolKind::RotateView)),
    ("Gaussian Blur", Run::Filter(Filter::GaussianBlur(4))),
    ("Unsharp Mask", Run::Filter(Filter::UnsharpMask(100))),
    ("High Pass", Run::Filter(Filter::HighPass(4))),
    ("Minimum", Run::Filter(Filter::MINIMUM)),
    ("Add Noise", Run::Filter(Filter::AddNoise(20))),
    ("Invert", Run::Filter(Filter::Invert)),
    ("Desaturate", Run::Filter(Filter::Desaturate)),
    ("Fade", Run::Fade),
    ("Free Transform", Run::FreeTransform),
    ("Export As", Run::ExportAs),
    ("Image Size", Run::ImageSize),
    ("Canvas Size", Run::CanvasSize),
    ("Select Subject", Run::SelectSubject),
    ("Remove Background", Run::RemoveBackground),
    ("Preferences", Run::Preferences),
    ("New Layer", Run::NewLayer),
];

impl PhotoRustApp {
    pub(super) fn render_search(&mut self, ctx: &egui::Context) {
        let Some(mut search) = self.search.take() else {
            return;
        };
        let (enter, escape) = ctx.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
        let mut chosen = None;
        egui::Modal::new(egui::Id::new("search")).show(ctx, |ui| {
            ui.set_width(300.0);
            ui.add(egui::TextEdit::singleline(&mut search.query).hint_text("Search tools and commands")).request_focus();
            let query = search.query.to_lowercase();
            let found: Vec<_> = ENTRIES.iter().filter(|(name, _)| name.to_lowercase().contains(&query)).collect();
            if found.is_empty() {
                ui.label("No match");
            }
            egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                for (i, (name, run)) in found.into_iter().enumerate() {
                    // Enter runs the first match.
                    if ui.selectable_label(i == 0, *name).clicked() || (i == 0 && enter) {
                        chosen = Some(*run);
                    }
                }
            });
        });
        match chosen {
            Some(run) => self.run_found(run),
            None if !escape => self.search = Some(search),
            None => {}
        }
    }

    fn run_found(&mut self, run: Run) {
        match run {
            Run::Tool(tool) => self.select_tool(tool),
            Run::Filter(filter) => self.start_filter(filter),
            Run::Fade => self.start_fade(),
            Run::FreeTransform => self.begin_transform(),
            Run::ExportAs => self.open_export_dialog(),
            Run::ImageSize => self.open_size_dialog(false),
            Run::CanvasSize => self.open_size_dialog(true),
            Run::SelectSubject => self.select_subject(false),
            Run::RemoveBackground => self.select_subject(true),
            Run::Preferences => self.open_preferences(),
            Run::NewLayer => {
                let added = self.engine.add_layer(None).map(|_| ());
                self.report(added);
            }
        }
    }
}
