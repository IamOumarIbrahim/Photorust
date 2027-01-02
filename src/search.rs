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
pub(super) enum Run {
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
    /// Any other menu command.
    Do(fn(&mut PhotoRustApp)),
}

pub(super) const ENTRIES: &[(&str, Run)] = &[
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
    ("Paint Bucket Tool", Run::Tool(ToolKind::Fill)),
    ("Rectangle Tool", Run::Tool(ToolKind::Rect)),
    ("Ellipse Tool", Run::Tool(ToolKind::Ellipse)),
    ("Hand Tool", Run::Tool(ToolKind::Hand)),
    ("Rectangular Marquee Tool", Run::Tool(ToolKind::MarqueeRect)),
    ("Elliptical Marquee Tool", Run::Tool(ToolKind::MarqueeEllipse)),
    ("Single Row Marquee Tool", Run::Tool(ToolKind::MarqueeRow)),
    ("Single Column Marquee Tool", Run::Tool(ToolKind::MarqueeColumn)),
    ("Polygonal Lasso Tool", Run::Tool(ToolKind::PolygonLasso)),
    ("Healing Brush Tool", Run::Tool(ToolKind::Healing)),
    ("Remove Tool", Run::Tool(ToolKind::Remove)),
    ("Dodge Tool", Run::Tool(ToolKind::Dodge)),
    ("Burn Tool", Run::Tool(ToolKind::Burn)),
    ("Sponge Tool", Run::Tool(ToolKind::Sponge)),
    ("Blur Tool", Run::Tool(ToolKind::Blur)),
    ("Sharpen Tool", Run::Tool(ToolKind::Sharpen)),
    ("Smudge Tool", Run::Tool(ToolKind::Smudge)),
    ("Pen Tool", Run::Tool(ToolKind::Pen)),
    ("Box Blur", Run::Filter(Filter::BoxBlur(4))),
    ("Motion Blur", Run::Filter(Filter::MotionBlur(0, 10))),
    ("Surface Blur", Run::Filter(Filter::SurfaceBlur(5, 15))),
    ("Radial Blur", Run::Filter(Filter::RadialBlur(10, 0))),
    ("Lens Blur", Run::Filter(Filter::LensBlur(8))),
    ("Smart Sharpen", Run::Filter(Filter::SmartSharpen(100, 2, 10))),
    ("Median", Run::Filter(Filter::Median(2))),
    ("Dust and Scratches", Run::Filter(Filter::DustAndScratches(1, 0))),
    ("Reduce Noise", Run::Filter(Filter::ReduceNoise(6, 60))),
    ("Mosaic", Run::Filter(Filter::Mosaic(10))),
    ("Emboss", Run::Filter(Filter::Emboss)),
    ("Find Edges", Run::Filter(Filter::FindEdges)),
    ("Pinch", Run::Filter(Filter::Pinch(50))),
    ("Ripple", Run::Filter(Filter::Ripple(5, 40))),
    ("Twirl", Run::Filter(Filter::Twirl(90))),
    ("Lens Correction", Run::Filter(Filter::LensCorrection(0, 0))),
    ("Auto Tone", Run::Filter(Filter::AutoTone)),
    ("Auto Contrast", Run::Filter(Filter::AutoContrast)),
    ("Auto Color", Run::Filter(Filter::AutoColor)),
    ("Levels", Run::Filter(Filter::Levels(0, 100, 255))),
    ("Curves", Run::Filter(Filter::Curves(crate::filters::CURVE_INPUTS))),
    ("Hue/Saturation", Run::Filter(Filter::HueSaturation(0, 0, 0))),
    ("Brightness/Contrast", Run::Filter(Filter::BrightnessContrast(0, 0))),
    ("Exposure", Run::Filter(Filter::Exposure(0))),
    ("Color Balance", Run::Filter(Filter::ColorBalance(0, 0, 0))),
    ("Black & White", Run::Filter(Filter::BLACK_WHITE)),
    ("Photo Filter", Run::Filter(Filter::PHOTO_FILTER)),
    ("Vibrance", Run::Filter(Filter::Vibrance(0, 0, 0, 0))),
    ("Camera Raw", Run::Filter(Filter::CameraRaw([0; 12]))),
    ("New Project", Run::Do(|a| a.new_project())),
    ("Open", Run::Do(|a| a.open_picture())),
    ("Save", Run::Do(|a| a.perform_save())),
    ("Save As", Run::Do(|a| a.open_native_file_dialog(super::FileDialogKind::SaveAs))),
    ("Save a Copy", Run::Do(|a| a.open_native_file_dialog(super::FileDialogKind::SaveCopy))),
    ("Place Embedded", Run::Do(|a| a.open_native_file_dialog(super::FileDialogKind::Place))),
    ("Import Image", Run::Do(|a| a.open_native_file_dialog(super::FileDialogKind::Import))),
    ("Cut", Run::Do(|a| a.cut_layer())),
    ("Copy", Run::Do(|a| { a.copy_layer(false); })),
    ("Copy Merged", Run::Do(|a| { a.copy_layer(true); })),
    ("Paste", Run::Do(|a| a.paste_clipboard(false))),
    ("Paste in Place", Run::Do(|a| a.paste_clipboard(true))),
    ("Fill", Run::Do(|a| a.start_fill())),
    ("Stroke", Run::Do(|a| a.start_amount(None))),
    ("Content-Aware Fill", Run::Do(|a| a.start_content_fill())),
    ("Puppet Warp", Run::Do(|a| a.begin_puppet_warp())),
    ("Warp", Run::Do(|a| a.begin_warp())),
    ("Skew", Run::Do(|a| a.begin_distort(super::warp_ui::Corner::Skew))),
    ("Distort", Run::Do(|a| a.begin_distort(super::warp_ui::Corner::Distort))),
    ("Perspective", Run::Do(|a| a.begin_distort(super::warp_ui::Corner::Perspective))),
    ("Select All", Run::Do(|a| a.select_all())),
    ("Deselect", Run::Do(|a| a.deselect())),
    ("Inverse Selection", Run::Do(|a| a.invert_selection())),
    ("Transform Selection", Run::Do(|a| a.begin_transform_selection())),
    ("Color Range", Run::Do(|a| a.open_refine(true, false))),
    ("Select and Mask", Run::Do(|a| a.open_refine(false, false))),
    ("Liquify", Run::Do(|a| a.start_liquify())),
    ("Fit on Screen", Run::Do(|a| a.fit_on_screen())),
    ("Print Size", Run::Do(|a| a.print_size())),
    ("Reset Workspace", Run::Do(|a| a.reset_workspace())),
    ("Undo", Run::Do(|a| { a.engine.undo(); })),
    ("Redo", Run::Do(|a| { a.engine.redo(); })),
    ("Toggle Last State", Run::Do(|a| { a.engine.toggle_last_state(); })),
    ("Revert", Run::Do(|a| { let done = a.engine.revert(); a.report(done); })),
    ("Reselect", Run::Do(|a| { let done = a.engine.reselect(); a.report(done); })),
    ("Grow Selection", Run::Do(|a| { let done = a.engine.grow_selection(false); a.report(done); })),
    ("Similar", Run::Do(|a| { let done = a.engine.grow_selection(true); a.report(done); })),
    ("Crop to Selection", Run::Do(|a| { let done = a.engine.crop_to_selection(); a.report(done); })),
    ("Trim", Run::Do(|a| { let done = a.engine.trim(); a.report(done); })),
    ("Reveal All", Run::Do(|a| { let done = a.engine.reveal_all(); a.report(done); })),
    ("Duplicate Image", Run::Do(|a| { let done = a.engine.duplicate_document(); a.report(done); })),
    ("Delete Layer", Run::Do(|a| { let done = a.engine.delete_active_layer(); a.report(done); })),
    ("Duplicate Layer", Run::Do(|a| { let done = a.engine.duplicate_active_layer().map(|_| ()); a.report(done); })),
    ("Merge Down", Run::Do(|a| { let done = a.engine.merge_down(); a.report(done); })),
    ("Merge Visible", Run::Do(|a| { let done = a.engine.merge_visible(); a.report(done); })),
    ("Flatten Image", Run::Do(|a| { let done = a.engine.flatten(); a.report(done); })),
    ("Group Layers", Run::Do(|a| { let done = a.engine.group_active_layer(); a.report(done); })),
    ("Ungroup Layers", Run::Do(|a| { let done = a.engine.ungroup(); a.report(done); })),
    ("Create/Release Clipping Mask", Run::Do(|a| { let done = a.engine.toggle_clipping(); a.report(done); })),
    ("Flip Layer Horizontal", Run::Do(|a| { let done = a.engine.flip_active_layer_horizontal(); a.report(done); })),
    ("Flip Layer Vertical", Run::Do(|a| { let done = a.engine.flip_active_layer_vertical(); a.report(done); })),
    ("Convert to Grayscale", Run::Do(|a| { let done = a.engine.convert_to_grayscale(); a.report(done); })),
    ("Last Filter", Run::Do(|a| { let done = a.engine.last_filter_again(); a.report(done); })),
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
            Run::Do(command) => {
                command(self);
                self.force_full_upload = true;
            }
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
