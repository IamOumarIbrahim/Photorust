use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc::{self, Receiver};
use std::thread;

use chrono::Local;
use eframe::egui::{
    self, Color32, ColorImage, CursorIcon, Pos2, Rect, RichText, Sense, Stroke, TextureHandle,
    TextureOptions, Vec2, ViewportCommand,
};

use crate::canvas::{Adjustments, CanvasSpec, DirtyRect, ToolKind, default_presets};
use crate::config::LayoutConfig;
use crate::engine::RustEngine;
use crate::projects::ProjectMeta;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Screen {
    Projects,
    CanvasPicker,
    Editor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RightTab {
    Layers,
    Adjustments,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FileDialogKind {
    Import,
    Export,
}

#[derive(Debug)]
struct FileDialogResult {
    kind: FileDialogKind,
    path: Option<PathBuf>,
}

#[derive(Debug, Clone)]
enum Dialog {
    None,
    ConfirmCloseProject { then_exit_app: bool },
    SavePrompt { then_exit_app: bool },
    ConfirmCloseApp,
    DeleteProject { id: String, name: String },
    RenameProject { id: String, name: String },
}

pub struct PhotoRustApp {
    engine: RustEngine,
    screen: Screen,
    layout: LayoutConfig,
    /// When true, SidePanels apply exact saved widths once (overriding egui's internal panel memory).
    apply_layout_widths_frames: u8,
    projects_cache: Vec<ProjectMeta>,
    search_query: String,

    // Status feedback
    status_message: String,
    status_is_error: bool,
    last_saved_label: Option<String>,

    // Canvas creation screen state
    new_name: String,
    new_width: u32,
    new_height: u32,
    new_bg_rgb: [u8; 3],
    new_bg_transparent: bool,
    canvas_error: Option<String>,

    // Editor state
    tool: ToolKind,
    last_paint_tool: ToolKind,
    last_shape_tool: ToolKind,
    brush_color: [u8; 4],
    brush_size: f32,
    brush_opacity: f32,
    brush_hardness: f32,
    fill_tolerance: u8,
    shape_filled: bool,
    right_tab: RightTab,
    adjustments: Adjustments,
    blur_radius: u32,
    zoom: f32,
    pan: Vec2,
    canvas_texture: Option<TextureHandle>,
    force_full_upload: bool,
    last_paint_pos: Option<Pos2>,
    shape_start: Option<Pos2>,
    shape_current: Option<Pos2>,
    is_painting: bool,
    editing_layer_name: Option<(usize, String)>,

    // Hover menus for grouped tool icons
    paint_menu_open: bool,
    shapes_menu_open: bool,

    // Async native file explorer dialog
    file_dialog_rx: Option<Receiver<FileDialogResult>>,

    // Dialog / shutdown state
    dialog: Dialog,
    allow_close: bool,
}

impl PhotoRustApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let engine = RustEngine::with_defaults();
        let layout = engine.config_store.read_layout_config().unwrap_or_default();
        let projects_cache = engine.projects.read_projects_list().unwrap_or_default();

        apply_theme(&cc.egui_ctx, layout.dark_mode);

        let default_brush = engine.config.default_brush_color;
        let default_size = engine.config.default_brush_size;
        let default_width = engine.config.default_width;
        let default_height = engine.config.default_height;
        let default_bg = engine.config.default_background;
        let default_zoom = layout.default_zoom.clamp(0.1, 8.0);

        Self {
            engine,
            screen: Screen::Projects,
            layout,
            apply_layout_widths_frames: 2,
            projects_cache,
            search_query: String::new(),
            status_message: "Ready".to_string(),
            status_is_error: false,
            last_saved_label: None,
            new_name: "Untitled Project".to_string(),
            new_width: default_width,
            new_height: default_height,
            new_bg_rgb: [default_bg[0], default_bg[1], default_bg[2]],
            new_bg_transparent: default_bg[3] == 0,
            canvas_error: None,
            tool: ToolKind::Brush,
            last_paint_tool: ToolKind::Brush,
            last_shape_tool: ToolKind::Rect,
            brush_color: default_brush,
            brush_size: default_size,
            brush_opacity: 1.0,
            brush_hardness: 0.7,
            fill_tolerance: 18,
            shape_filled: false,
            right_tab: RightTab::Layers,
            adjustments: Adjustments::default(),
            blur_radius: 0,
            zoom: default_zoom,
            pan: Vec2::ZERO,
            canvas_texture: None,
            force_full_upload: true,
            last_paint_pos: None,
            shape_start: None,
            shape_current: None,
            is_painting: false,
            editing_layer_name: None,
            paint_menu_open: false,
            shapes_menu_open: false,
            file_dialog_rx: None,
            dialog: Dialog::None,
            allow_close: false,
        }
    }

    fn set_status(&mut self, msg: impl Into<String>, is_error: bool) {
        self.status_message = msg.into();
        self.status_is_error = is_error;
    }

    fn select_tool(&mut self, tool: ToolKind) {
        self.tool = tool;
        match tool {
            ToolKind::Brush | ToolKind::Eraser => self.last_paint_tool = tool,
            ToolKind::Rect | ToolKind::Ellipse => self.last_shape_tool = tool,
            _ => {}
        }
    }

    fn refresh_projects(&mut self) {
        match self.engine.projects.read_projects_list() {
            Ok(list) => self.projects_cache = list,
            Err(e) => self.set_status(format!("Failed to load projects: {e}"), true),
        }
    }

    fn create_project_from_picker(&mut self, ctx: &egui::Context) {
        let bg = if self.new_bg_transparent {
            [0, 0, 0, 0]
        } else {
            [self.new_bg_rgb[0], self.new_bg_rgb[1], self.new_bg_rgb[2], 255]
        };
        let spec = CanvasSpec {
            name: self.new_name.clone(),
            width: self.new_width,
            height: self.new_height,
            background: bg,
        };

        // UML: GUI -> Eng : runProject() -> Config::readConfig() -> projectRunning
        match self.engine.run_project(spec) {
            Ok(_engine_cfg) => {
                // UML: GUI -> Config : readLayoutConfig() -> show saved layout
                match self.engine.config_store.read_layout_config() {
                    Ok(layout) => {
                        self.layout = layout;
                        apply_theme(ctx, self.layout.dark_mode);
                    }
                    Err(e) => {
                        self.set_status(format!("Layout config warning: {e}"), true);
                    }
                }
                self.canvas_error = None;
                self.canvas_texture = None;
                self.force_full_upload = true;
                self.apply_layout_widths_frames = 2;
                self.pan = Vec2::ZERO;
                self.zoom = self.fit_zoom_for_default();
                self.last_saved_label = None;
                self.adjustments = Adjustments::default();
                self.blur_radius = 0;
                self.screen = Screen::Editor;
                self.set_status("Project created — ready to edit", false);
            }
            Err(e) => {
                self.canvas_error = Some(e.to_string());
            }
        }
    }

    fn open_existing_project(&mut self, id: &str, ctx: &egui::Context) {
        match self.engine.open_project(id) {
            Ok(_cfg) => {
                if let Ok(layout) = self.engine.config_store.read_layout_config() {
                    self.layout = layout;
                    apply_theme(ctx, self.layout.dark_mode);
                }
                self.canvas_texture = None;
                self.force_full_upload = true;
                self.apply_layout_widths_frames = 2;
                self.pan = Vec2::ZERO;
                self.zoom = self.fit_zoom_for_default();
                self.last_saved_label =
                    Some(format!("Opened at {}", Local::now().format("%H:%M:%S")));
                self.adjustments = Adjustments::default();
                self.blur_radius = 0;
                self.screen = Screen::Editor;
                if let Some(meta) = self.engine.check_project() {
                    let name = meta.name.clone();
                    self.set_status(format!("Opened \"{name}\""), false);
                }
            }
            Err(e) => {
                self.set_status(format!("Failed to open project: {e}"), true);
            }
        }
    }

    fn fit_zoom_for_default(&self) -> f32 {
        if let Some(meta) = self.engine.check_project() {
            let max_w = 1000.0 / meta.width.max(1) as f32;
            let max_h = 660.0 / meta.height.max(1) as f32;
            max_w.min(max_h).clamp(0.15, 2.0)
        } else {
            1.0
        }
    }

    /// UML: GUI -> Eng : saveProject()
    fn perform_save(&mut self) {
        if self.engine.active.as_ref().is_some_and(|a| a.has_live_preview()) {
            self.engine.commit_live_preview();
            self.adjustments = Adjustments::default();
            self.blur_radius = 0;
        }
        match self.engine.save_project() {
            Ok(outcome) => {
                let msg = outcome.status_message();
                self.last_saved_label = Some(msg.clone());
                self.set_status(msg, false);
                self.refresh_projects();
            }
            Err(e) => {
                self.set_status(format!("Save failed: {e}"), true);
            }
        }
    }

    /// UML: GUI -> Eng : retireProject(save)
    fn perform_retire_project(&mut self, save: bool, then_exit_app: bool, ctx: &egui::Context) {
        self.engine.cancel_live_preview();
        self.adjustments = Adjustments::default();
        self.blur_radius = 0;

        match self.engine.retire_project(save) {
            Ok(saved) => {
                self.canvas_texture = None;
                self.force_full_upload = true;
                self.editing_layer_name = None;
                self.refresh_projects();
                if let Some(outcome) = saved {
                    self.last_saved_label = Some(outcome.status_message());
                } else {
                    self.last_saved_label = None;
                }
                if then_exit_app {
                    self.perform_stop_engine_and_exit(ctx);
                } else {
                    self.screen = Screen::Projects;
                    self.set_status(
                        if save {
                            "Project saved and closed"
                        } else {
                            "Project closed without saving"
                        },
                        false,
                    );
                }
            }
            Err(e) => {
                self.set_status(format!("Failed to close project: {e}"), true);
            }
        }
    }

    /// UML: GUI -> Eng : stopEngine()
    fn perform_stop_engine_and_exit(&mut self, ctx: &egui::Context) {
        self.engine.cancel_live_preview();
        let _ = self.engine.config_store.save_layout_config(&self.layout);
        self.engine.stop_engine();
        self.allow_close = true;
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }

    fn save_layout(&mut self) {
        match self.engine.config_store.save_layout_config(&self.layout) {
            Ok(()) => self.set_status(
                format!(
                    "Layout saved (Tools {:.0}px, Layers {:.0}px)",
                    self.layout.tools_panel_width, self.layout.layers_panel_width
                ),
                false,
            ),
            Err(e) => self.set_status(format!("Failed to save layout: {e}"), true),
        }
    }

    fn open_native_file_dialog(&mut self, kind: FileDialogKind) {
        if self.file_dialog_rx.is_some() {
            return;
        }
        let default_ext = self.engine.config.default_export_format.clone();
        let project_name = self
            .engine
            .check_project()
            .map(|m| m.name.replace(' ', "_"))
            .unwrap_or_else(|| "export".into());

        let (tx, rx) = mpsc::channel();
        self.file_dialog_rx = Some(rx);

        thread::spawn(move || {
            let path = match kind {
                FileDialogKind::Import => run_open_dialog(),
                FileDialogKind::Export => {
                    let start = dirs::picture_dir()
                        .or_else(dirs::home_dir)
                        .unwrap_or_else(|| PathBuf::from("."))
                        .join(format!("{project_name}.{default_ext}"));
                    run_save_dialog(&start)
                }
            };
            let _ = tx.send(FileDialogResult { kind, path });
        });
    }

    fn poll_file_dialog(&mut self, ctx: &egui::Context) {
        let result = if let Some(rx) = &self.file_dialog_rx {
            match rx.try_recv() {
                Ok(res) => Some(res),
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(80));
                    return;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.file_dialog_rx = None;
                    return;
                }
            }
        } else {
            return;
        };

        self.file_dialog_rx = None;
        if let Some(res) = result
            && let Some(path) = res.path
        {
            match res.kind {
                FileDialogKind::Import => match self.engine.import_image_as_layer(&path) {
                    Ok(_) => {
                        self.force_full_upload = true;
                        self.set_status(
                            format!("Imported {}", path.file_name().unwrap_or_default().to_string_lossy()),
                            false,
                        );
                    }
                    Err(e) => self.set_status(format!("Import failed: {e}"), true),
                },
                FileDialogKind::Export => {
                    let path = if path.extension().is_none() {
                        path.with_extension(&self.engine.config.default_export_format)
                    } else {
                        path
                    };
                    match self.engine.export_flattened(&path) {
                        Ok(()) => self.set_status(
                            format!("Exported to {}", path.display()),
                            false,
                        ),
                        Err(e) => self.set_status(format!("Export failed: {e}"), true),
                    }
                }
            }
        }
    }

    fn ensure_canvas_texture(&mut self, ctx: &egui::Context) {
        let Some(active) = self.engine.active.as_mut() else {
            return;
        };

        let w = active.meta.width as usize;
        let h = active.meta.height as usize;

        if self.force_full_upload || self.canvas_texture.is_none() {
            let pixels = active.composite();
            let image = ColorImage::from_rgba_unmultiplied([w, h], pixels);
            match &mut self.canvas_texture {
                Some(tex) => tex.set(image, TextureOptions::NEAREST),
                None => {
                    self.canvas_texture = Some(ctx.load_texture(
                        "photorust_canvas",
                        image,
                        TextureOptions::NEAREST,
                    ));
                }
            }
            self.force_full_upload = false;
            return;
        }

        if let Some(maybe_rect) = active.sync_composite() {
            if let Some(tex) = &mut self.canvas_texture {
                match maybe_rect {
                    Some(rect) => {
                        let partial = extract_partial_image(&active.composite_cache, w, rect);
                        tex.set_partial(
                            [rect.x0 as usize, rect.y0 as usize],
                            partial,
                            TextureOptions::NEAREST,
                        );
                    }
                    None => {
                        let image = ColorImage::from_rgba_unmultiplied([w, h], &active.composite_cache);
                        tex.set(image, TextureOptions::NEAREST);
                    }
                }
            }
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if !matches!(self.dialog, Dialog::None) {
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.dialog = Dialog::None;
            }
            return;
        }

        let input = ctx.input(|i| {
            (
                i.modifiers.ctrl || i.modifiers.command,
                i.modifiers.shift,
                i.key_pressed(egui::Key::S),
                i.key_pressed(egui::Key::Z),
                i.key_pressed(egui::Key::Y),
                i.key_pressed(egui::Key::N),
                i.key_pressed(egui::Key::W),
                i.key_pressed(egui::Key::Q),
                i.key_pressed(egui::Key::B),
                i.key_pressed(egui::Key::E),
                i.key_pressed(egui::Key::G),
                i.key_pressed(egui::Key::I),
                i.key_pressed(egui::Key::R),
                i.key_pressed(egui::Key::O),
            )
        });
        let (ctrl, shift, s, z, y, n, w, q, b, e, g, i_key, r, o) = input;

        if ctrl && q {
            self.dialog = Dialog::ConfirmCloseApp;
            return;
        }
        if ctrl && n && self.screen != Screen::CanvasPicker {
            self.canvas_error = None;
            self.screen = Screen::CanvasPicker;
            return;
        }
        if self.screen == Screen::Editor && !ctx.wants_keyboard_input() {
            if ctrl && s {
                self.perform_save();
            } else if ctrl && z && shift {
                if self.engine.redo() {
                    self.force_full_upload = true;
                    self.set_status("Redo", false);
                }
            } else if ctrl && z {
                if self.engine.undo() {
                    self.force_full_upload = true;
                    self.set_status("Undo", false);
                }
            } else if ctrl && y {
                if self.engine.redo() {
                    self.force_full_upload = true;
                    self.set_status("Redo", false);
                }
            } else if ctrl && w {
                self.dialog = Dialog::ConfirmCloseProject {
                    then_exit_app: false,
                };
            } else if !ctrl {
                if b {
                    self.select_tool(ToolKind::Brush);
                } else if e {
                    self.select_tool(ToolKind::Eraser);
                } else if g {
                    self.select_tool(ToolKind::Fill);
                } else if i_key {
                    self.select_tool(ToolKind::Eyedropper);
                } else if r {
                    self.select_tool(ToolKind::Rect);
                } else if o {
                    self.select_tool(ToolKind::Ellipse);
                }
            }
        }
    }

    fn render_projects_screen(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("projects_header").show(ctx, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.heading(RichText::new("Photorust").strong().size(22.0));
                ui.label(
                    RichText::new("Layered Photo & Canvas Studio")
                        .weak()
                        .size(13.0),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .button(RichText::new("+ New Project").strong())
                        .clicked()
                    {
                        self.canvas_error = None;
                        self.new_name = format!("Project {}", self.projects_cache.len() + 1);
                        self.screen = Screen::CanvasPicker;
                    }
                    let theme_label = if self.layout.dark_mode {
                        "Light"
                    } else {
                        "Dark"
                    };
                    if ui.button(theme_label).clicked() {
                        self.layout.dark_mode = !self.layout.dark_mode;
                        apply_theme(ctx, self.layout.dark_mode);
                        let _ = self.engine.config_store.save_layout_config(&self.layout);
                    }
                    if ui.button("Refresh").clicked() {
                        self.refresh_projects();
                    }
                    if ui.button("Quit").clicked() {
                        self.dialog = Dialog::ConfirmCloseApp;
                    }
                });
            });
            ui.add_space(6.0);
        });

        if self.layout.show_status_bar {
            self.render_status_bar(ctx);
        }

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.label("Search:");
                ui.add(
                    egui::TextEdit::singleline(&mut self.search_query)
                        .hint_text("Filter projects by name...")
                        .desired_width(280.0),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("{} project(s)", self.projects_cache.len())).weak(),
                    );
                });
            });
            ui.add_space(12.0);
            ui.separator();
            ui.add_space(12.0);

            let query = self.search_query.trim().to_lowercase();
            let filtered: Vec<ProjectMeta> = self
                .projects_cache
                .iter()
                .filter(|p| query.is_empty() || p.name.to_lowercase().contains(&query))
                .cloned()
                .collect();

            if filtered.is_empty() {
                ui.vertical_centered(|ui| {
                    ui.add_space(80.0);
                    ui.heading("No projects yet");
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("Create a new canvas to start painting or editing images.")
                            .weak(),
                    );
                    ui.add_space(16.0);
                    if ui
                        .button(RichText::new("  + Create Your First Project  ").size(16.0))
                        .clicked()
                    {
                        self.canvas_error = None;
                        self.new_name = "Untitled Project".to_string();
                        self.screen = Screen::CanvasPicker;
                    }
                });
                return;
            }

            let mut open_id: Option<String> = None;
            let mut rename_req: Option<(String, String)> = None;
            let mut delete_req: Option<(String, String)> = None;

            egui::ScrollArea::vertical().show(ui, |ui| {
                for proj in &filtered {
                    egui::Frame::group(ui.style())
                        .inner_margin(egui::Margin::same(12))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (swatch_rect, _) = ui.allocate_exact_size(
                                    Vec2::new(56.0, 40.0),
                                    Sense::hover(),
                                );
                                if proj.background[3] == 0 {
                                    draw_checkerboard(ui.painter(), swatch_rect, 8.0);
                                } else {
                                    ui.painter().rect_filled(
                                        swatch_rect,
                                        4.0,
                                        Color32::from_rgb(
                                            proj.background[0],
                                            proj.background[1],
                                            proj.background[2],
                                        ),
                                    );
                                }
                                ui.painter().rect_stroke(
                                    swatch_rect,
                                    4.0,
                                    Stroke::new(1.0_f32, Color32::from_gray(120)),
                                    egui::StrokeKind::Inside,
                                );

                                ui.add_space(8.0);
                                ui.vertical(|ui| {
                                    ui.label(RichText::new(&proj.name).strong().size(16.0));
                                    let updated_local = proj
                                        .updated_at
                                        .with_timezone(&Local)
                                        .format("%Y-%m-%d %H:%M:%S");
                                    ui.label(
                                        RichText::new(format!(
                                            "{} × {} px  •  {} layer(s)  •  Updated {}",
                                            proj.width, proj.height, proj.layer_count, updated_local
                                        ))
                                        .weak()
                                        .size(12.0),
                                    );
                                });

                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui.button("Delete").clicked() {
                                            delete_req = Some((proj.id.clone(), proj.name.clone()));
                                        }
                                        if ui.button("Rename").clicked() {
                                            rename_req = Some((proj.id.clone(), proj.name.clone()));
                                        }
                                        if ui.button(RichText::new("Open").strong()).clicked() {
                                            open_id = Some(proj.id.clone());
                                        }
                                    },
                                );
                            });
                        });
                    ui.add_space(8.0);
                }
            });

            if let Some(id) = open_id {
                self.open_existing_project(&id, ctx);
            }
            if let Some((id, name)) = rename_req {
                self.dialog = Dialog::RenameProject { id, name };
            }
            if let Some((id, name)) = delete_req {
                self.dialog = Dialog::DeleteProject { id, name };
            }
        });
    }

    fn render_canvas_picker(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("canvas_picker_header").show(ctx, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button("← Back to Projects").clicked() {
                    self.screen = Screen::Projects;
                }
                ui.separator();
                ui.heading("Select Canvas");
            });
            ui.add_space(6.0);
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Project Name:").strong());
                    ui.add(
                        egui::TextEdit::singleline(&mut self.new_name)
                            .desired_width(340.0)
                            .hint_text("Enter project name"),
                    );
                });

                ui.add_space(16.0);
                ui.label(RichText::new("Canvas Presets (click anywhere on a card)").strong().size(15.0));
                ui.add_space(8.0);

                let presets = default_presets();
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(12.0, 12.0);
                    for preset in presets {
                        let selected =
                            self.new_width == preset.width && self.new_height == preset.height;
                        let card_size = Vec2::new(205.0, 108.0);
                        let (rect, resp) = ui.allocate_exact_size(card_size, Sense::click());
                        let resp = resp.on_hover_cursor(CursorIcon::PointingHand);

                        let fill = if selected {
                            ui.visuals().selection.bg_fill
                        } else if resp.hovered() {
                            ui.visuals().widgets.hovered.bg_fill
                        } else {
                            ui.visuals().faint_bg_color
                        };
                        let border_color = if selected {
                            Color32::from_rgb(56, 189, 248)
                        } else if resp.hovered() {
                            ui.visuals().widgets.hovered.fg_stroke.color
                        } else {
                            ui.visuals().widgets.noninteractive.bg_stroke.color
                        };

                        ui.painter().rect_filled(rect, 8.0, fill);
                        ui.painter().rect_stroke(
                            rect,
                            8.0,
                            Stroke::new(if selected { 2.0_f32 } else { 1.0_f32 }, border_color),
                            egui::StrokeKind::Inside,
                        );

                        // Aspect-ratio preview badge
                        let aspect = preset.width as f32 / preset.height as f32;
                        let (pw, ph) = if aspect >= 1.0 {
                            (34.0, (34.0 / aspect).max(14.0))
                        } else {
                            ((30.0 * aspect).max(14.0), 30.0)
                        };
                        let preview_rect = Rect::from_center_size(
                            Pos2::new(rect.right() - 28.0, rect.top() + 30.0),
                            Vec2::new(pw, ph),
                        );
                        ui.painter().rect_stroke(
                            preview_rect,
                            2.0,
                            Stroke::new(1.5_f32, if selected { Color32::WHITE } else { Color32::from_gray(150) }),
                            egui::StrokeKind::Inside,
                        );

                        let text_color = if selected {
                            ui.visuals().strong_text_color()
                        } else {
                            ui.visuals().text_color()
                        };
                        let inner = rect.shrink2(Vec2::new(14.0, 12.0));
                        ui.painter().text(
                            Pos2::new(inner.left(), inner.top() + 2.0),
                            egui::Align2::LEFT_TOP,
                            &preset.name,
                            egui::FontId::proportional(15.0),
                            text_color,
                        );
                        ui.painter().text(
                            Pos2::new(inner.left(), inner.top() + 28.0),
                            egui::Align2::LEFT_TOP,
                            format!("{} × {} px", preset.width, preset.height),
                            egui::FontId::monospace(12.0),
                            text_color,
                        );
                        ui.painter().text(
                            Pos2::new(inner.left(), inner.top() + 52.0),
                            egui::Align2::LEFT_TOP,
                            &preset.description,
                            egui::FontId::proportional(11.5),
                            ui.visuals().weak_text_color(),
                        );
                        if selected {
                            ui.painter().text(
                                Pos2::new(inner.left(), inner.bottom()),
                                egui::Align2::LEFT_BOTTOM,
                                "Selected",
                                egui::FontId::proportional(11.0),
                                Color32::from_rgb(56, 189, 248),
                            );
                        }

                        if resp.clicked() {
                            self.new_width = preset.width;
                            self.new_height = preset.height;
                        }
                    }
                });

                ui.add_space(20.0);
                ui.separator();
                ui.add_space(14.0);
                ui.label(RichText::new("Custom Dimensions & Background").strong().size(15.0));
                ui.add_space(10.0);

                egui::Grid::new("custom_canvas_grid")
                    .num_columns(2)
                    .spacing([18.0, 12.0])
                    .show(ui, |ui| {
                        ui.label("Width (px):");
                        ui.add(egui::DragValue::new(&mut self.new_width).range(16..=8192));
                        ui.end_row();

                        ui.label("Height (px):");
                        ui.add(egui::DragValue::new(&mut self.new_height).range(16..=8192));
                        ui.end_row();

                        ui.label("Background:");
                        ui.horizontal(|ui| {
                            let solid_resp = ui
                                .selectable_label(!self.new_bg_transparent, "  Solid Color  ")
                                .on_hover_cursor(CursorIcon::PointingHand);
                            if solid_resp.clicked() {
                                self.new_bg_transparent = false;
                            }
                            let trans_resp = ui
                                .selectable_label(self.new_bg_transparent, "  Transparent  ")
                                .on_hover_cursor(CursorIcon::PointingHand);
                            if trans_resp.clicked() {
                                self.new_bg_transparent = true;
                            }

                            ui.add_space(8.0);
                            if self.new_bg_transparent {
                                let (chk_rect, _) = ui.allocate_exact_size(
                                    Vec2::new(34.0, 22.0),
                                    Sense::hover(),
                                );
                                draw_checkerboard(ui.painter(), chk_rect, 6.0);
                                ui.painter().rect_stroke(
                                    chk_rect,
                                    3.0,
                                    Stroke::new(1.0_f32, Color32::from_gray(120)),
                                    egui::StrokeKind::Inside,
                                );
                                ui.label(RichText::new("No background (alpha)").weak().size(12.0));
                            } else {
                                ui.color_edit_button_srgb(&mut self.new_bg_rgb);
                                ui.label(
                                    RichText::new(format!(
                                        "#{:02X}{:02X}{:02X}",
                                        self.new_bg_rgb[0], self.new_bg_rgb[1], self.new_bg_rgb[2]
                                    ))
                                    .weak()
                                    .size(12.0),
                                );
                            }
                        });
                        ui.end_row();
                    });

                if let Some(err) = &self.canvas_error {
                    ui.add_space(10.0);
                    ui.colored_label(Color32::from_rgb(239, 68, 68), err);
                }

                ui.add_space(24.0);
                ui.horizontal(|ui| {
                    if ui
                        .button(RichText::new("  Create & Open Canvas  ").strong().size(15.0))
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked()
                    {
                        self.create_project_from_picker(ctx);
                    }
                    if ui
                        .button("Cancel")
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked()
                    {
                        self.screen = Screen::Projects;
                    }
                });
            });
        });
    }

    fn render_editor_screen(&mut self, ctx: &egui::Context) {
        self.ensure_canvas_texture(ctx);

        // Native-style top menu bar (File / Edit / View / Image)
        egui::TopBottomPanel::top("editor_menu_bar").show(ctx, |ui| {
            egui::menu::bar(ui, |ui| {
                ui.menu_button("File", |ui| {
                    if ui.button("New Project\tCtrl+N").clicked() {
                        ui.close_menu();
                        self.canvas_error = None;
                        self.screen = Screen::CanvasPicker;
                    }
                    if ui.button("Projects / Home").clicked() {
                        ui.close_menu();
                        self.dialog = Dialog::ConfirmCloseProject {
                            then_exit_app: false,
                        };
                    }
                    ui.separator();
                    if ui.button("Save\tCtrl+S").clicked() {
                        ui.close_menu();
                        self.perform_save();
                    }
                    if ui.button("Import Image...").clicked() {
                        ui.close_menu();
                        self.open_native_file_dialog(FileDialogKind::Import);
                    }
                    if ui.button("Export Image...").clicked() {
                        ui.close_menu();
                        self.open_native_file_dialog(FileDialogKind::Export);
                    }
                    ui.separator();
                    if ui.button("Close Project\tCtrl+W").clicked() {
                        ui.close_menu();
                        self.dialog = Dialog::ConfirmCloseProject {
                            then_exit_app: false,
                        };
                    }
                    if ui.button("Quit\tCtrl+Q").clicked() {
                        ui.close_menu();
                        self.dialog = Dialog::ConfirmCloseApp;
                    }
                });

                let (can_undo, can_redo) = match &self.engine.active {
                    Some(a) => (a.can_undo(), a.can_redo()),
                    None => (false, false),
                };

                ui.menu_button("Edit", |ui| {
                    if ui
                        .add_enabled(can_undo, egui::Button::new("Undo\tCtrl+Z"))
                        .clicked()
                    {
                        ui.close_menu();
                        if self.engine.undo() {
                            self.force_full_upload = true;
                            self.set_status("Undo", false);
                        }
                    }
                    if ui
                        .add_enabled(can_redo, egui::Button::new("Redo\tCtrl+Y"))
                        .clicked()
                    {
                        ui.close_menu();
                        if self.engine.redo() {
                            self.force_full_upload = true;
                            self.set_status("Redo", false);
                        }
                    }
                    ui.separator();
                    if ui.button("Clear Active Layer").clicked() {
                        ui.close_menu();
                        if self.engine.clear_active_layer().is_ok() {
                            self.force_full_upload = true;
                        }
                    }
                    if ui.button("Save Layout").clicked() {
                        ui.close_menu();
                        self.save_layout();
                    }
                });

                ui.menu_button("View", |ui| {
                    if ui.button("Zoom In").clicked() {
                        self.zoom = (self.zoom * 1.25).min(8.0);
                    }
                    if ui.button("Zoom Out").clicked() {
                        self.zoom = (self.zoom / 1.25).max(0.1);
                    }
                    if ui.button("Fit Canvas").clicked() {
                        self.zoom = self.fit_zoom_for_default();
                        self.pan = Vec2::ZERO;
                    }
                    ui.separator();
                    ui.checkbox(&mut self.layout.show_grid, "Show Grid");
                    ui.checkbox(&mut self.layout.show_tools_panel, "Tools Panel");
                    ui.checkbox(&mut self.layout.show_layers_panel, "Layers Panel");
                    ui.separator();
                    if ui
                        .button(if self.layout.dark_mode {
                            "Switch to Light Theme"
                        } else {
                            "Switch to Dark Theme"
                        })
                        .clicked()
                    {
                        ui.close_menu();
                        self.layout.dark_mode = !self.layout.dark_mode;
                        apply_theme(ctx, self.layout.dark_mode);
                    }
                });

                ui.menu_button("Image", |ui| {
                    if ui.button("Flip Layer Horizontal").clicked() {
                        ui.close_menu();
                        if self.engine.flip_active_layer_horizontal().is_ok() {
                            self.force_full_upload = true;
                        }
                    }
                    if ui.button("Flip Layer Vertical").clicked() {
                        ui.close_menu();
                        if self.engine.flip_active_layer_vertical().is_ok() {
                            self.force_full_upload = true;
                        }
                    }
                    ui.separator();
                    if ui.button("Adjustments & Filters").clicked() {
                        ui.close_menu();
                        self.layout.show_layers_panel = true;
                        self.right_tab = RightTab::Adjustments;
                    }
                });

                // Right-aligned compact document info + zoom
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Fit").clicked() {
                        self.zoom = self.fit_zoom_for_default();
                        self.pan = Vec2::ZERO;
                    }
                    if ui.small_button("+").clicked() {
                        self.zoom = (self.zoom * 1.25).min(8.0);
                    }
                    ui.label(RichText::new(format!("{:.0}%", self.zoom * 100.0)).size(12.0));
                    if ui.small_button("−").clicked() {
                        self.zoom = (self.zoom / 1.25).max(0.1);
                    }
                    ui.separator();
                    if let Some(a) = &self.engine.active {
                        let title = if a.dirty {
                            format!("{} *", a.meta.name)
                        } else {
                            a.meta.name.clone()
                        };
                        ui.label(
                            RichText::new(format!("{}×{}", a.meta.width, a.meta.height))
                                .weak()
                                .size(11.5),
                        );
                        ui.label(RichText::new(title).strong().size(12.5));
                    }
                });
            });
        });

        if self.layout.show_status_bar {
            self.render_status_bar(ctx);
        }

        // Left tools panel
        let force_widths = self.apply_layout_widths_frames > 0;
        if self.layout.show_tools_panel {
            let mut panel = egui::SidePanel::left("tools_panel").width_range(170.0..=340.0);
            panel = if force_widths {
                panel.exact_width(self.layout.tools_panel_width.clamp(170.0, 340.0))
            } else {
                panel.default_width(self.layout.tools_panel_width.clamp(170.0, 340.0))
            };
            let resp = panel.show(ctx, |ui| {
                ui.add_space(6.0);
                ui.label(RichText::new("Tools").strong());
                ui.separator();
                self.render_grouped_tool_icons(ui);

                ui.add_space(12.0);
                ui.separator();
                ui.label(RichText::new("Color").strong());
                ui.color_edit_button_srgba_unmultiplied(&mut self.brush_color);

                let palette: &[[u8; 4]] = &[
                    [24, 24, 27, 255],
                    [255, 255, 255, 255],
                    [239, 68, 68, 255],
                    [249, 115, 22, 255],
                    [234, 179, 8, 255],
                    [34, 197, 94, 255],
                    [59, 130, 246, 255],
                    [168, 85, 247, 255],
                ];
                ui.horizontal_wrapped(|ui| {
                    for &c in palette {
                        let color = Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3]);
                        let (rect, sw_resp) =
                            ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
                        let sw_resp = sw_resp.on_hover_cursor(CursorIcon::PointingHand);
                        ui.painter().rect_filled(rect, 3.0, color);
                        let stroke_color = if self.brush_color == c {
                            Color32::from_rgb(56, 189, 248)
                        } else {
                            Color32::from_gray(90)
                        };
                        ui.painter().rect_stroke(
                            rect,
                            3.0,
                            Stroke::new(1.5_f32, stroke_color),
                            egui::StrokeKind::Inside,
                        );
                        if sw_resp.clicked() {
                            self.brush_color = c;
                        }
                    }
                });

                ui.add_space(12.0);
                ui.separator();
                ui.label(RichText::new(self.tool.label()).strong().size(12.5));
                match self.tool {
                    ToolKind::Brush | ToolKind::Eraser => {
                        ui.add(egui::Slider::new(&mut self.brush_size, 1.0..=120.0).text("Size"));
                        ui.add(
                            egui::Slider::new(&mut self.brush_opacity, 0.05..=1.0).text("Opacity"),
                        );
                        ui.add(
                            egui::Slider::new(&mut self.brush_hardness, 0.05..=1.0)
                                .text("Hardness"),
                        );
                    }
                    ToolKind::Fill => {
                        ui.add(
                            egui::Slider::new(&mut self.fill_tolerance, 0..=120).text("Tolerance"),
                        );
                    }
                    ToolKind::Rect | ToolKind::Ellipse => {
                        ui.checkbox(&mut self.shape_filled, "Filled");
                        ui.add(egui::Slider::new(&mut self.brush_size, 1.0..=40.0).text("Stroke"));
                    }
                    ToolKind::Eyedropper => {
                        ui.label(RichText::new("Click canvas to sample color.").weak());
                    }
                }
            });
            if !force_widths {
                self.layout.tools_panel_width = resp.response.rect.width().clamp(170.0, 340.0);
            }
        }

        // Right panel (Layers & Adjustments)
        if self.layout.show_layers_panel {
            let mut panel = egui::SidePanel::right("layers_panel").width_range(220.0..=520.0);
            panel = if force_widths {
                panel.exact_width(self.layout.layers_panel_width.clamp(220.0, 520.0))
            } else {
                panel.default_width(self.layout.layers_panel_width.clamp(220.0, 520.0))
            };
            let prev_tab = self.right_tab;
            let resp = panel.show(ctx, |ui| {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.right_tab, RightTab::Layers, "Layers");
                    ui.selectable_value(
                        &mut self.right_tab,
                        RightTab::Adjustments,
                        "Adjustments",
                    );
                });
                ui.separator();

                if prev_tab == RightTab::Adjustments && self.right_tab != RightTab::Adjustments {
                    self.engine.cancel_live_preview();
                    self.adjustments = Adjustments::default();
                    self.blur_radius = 0;
                    self.force_full_upload = true;
                }

                match self.right_tab {
                    RightTab::Layers => self.render_layers_tab(ui),
                    RightTab::Adjustments => self.render_adjustments_tab(ui),
                }
            });
            if !force_widths {
                self.layout.layers_panel_width = resp.response.rect.width().clamp(220.0, 520.0);
            }
        }

        if self.apply_layout_widths_frames > 0 {
            self.apply_layout_widths_frames -= 1;
        }

        // Center canvas viewport
        egui::CentralPanel::default().show(ctx, |ui| {
            let available = ui.available_rect_before_wrap();
            let response = ui.allocate_rect(available, Sense::click_and_drag());

            // Background behind canvas
            let bg = if self.layout.dark_mode {
                Color32::from_rgb(24, 24, 28)
            } else {
                Color32::from_rgb(225, 227, 232)
            };
            ui.painter().rect_filled(available, 0.0, bg);

            // Zoom with scroll wheel
            if response.hovered() {
                let scroll = ui.input(|i| i.raw_scroll_delta.y);
                if scroll.abs() > 0.1 {
                    let factor = if scroll > 0.0 { 1.1 } else { 1.0 / 1.1 };
                    self.zoom = (self.zoom * factor).clamp(0.1, 8.0);
                }
            }

            // Middle-button pan
            if response.dragged_by(egui::PointerButton::Middle) {
                self.pan += response.drag_delta();
            }

            let (cw, ch) = match &self.engine.active {
                Some(a) => (a.meta.width as f32, a.meta.height as f32),
                None => return,
            };

            let display_size = Vec2::new(cw * self.zoom, ch * self.zoom);
            let canvas_rect = Rect::from_center_size(available.center() + self.pan, display_size);

            // Transparency checkerboard
            draw_checkerboard(ui.painter(), canvas_rect, 12.0);

            if let Some(tex) = &self.canvas_texture {
                ui.painter().image(
                    tex.id(),
                    canvas_rect,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
            }

            // Adaptive grid overlay (works at ALL zoom levels!)
            if self.layout.show_grid {
                let candidate_steps: &[f32] = &[1.0, 4.0, 8.0, 16.0, 32.0, 64.0, 128.0, 256.0];
                let step = candidate_steps
                    .iter()
                    .copied()
                    .find(|&s| s * self.zoom >= 18.0)
                    .unwrap_or(256.0);
                let screen_step = step * self.zoom;
                let grid_stroke =
                    Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(120, 130, 145, 115));

                let mut x = canvas_rect.left() + screen_step;
                while x < canvas_rect.right() - 0.5 {
                    ui.painter().line_segment(
                        [
                            Pos2::new(x, canvas_rect.top()),
                            Pos2::new(x, canvas_rect.bottom()),
                        ],
                        grid_stroke,
                    );
                    x += screen_step;
                }
                let mut y = canvas_rect.top() + screen_step;
                while y < canvas_rect.bottom() - 0.5 {
                    ui.painter().line_segment(
                        [
                            Pos2::new(canvas_rect.left(), y),
                            Pos2::new(canvas_rect.right(), y),
                        ],
                        grid_stroke,
                    );
                    y += screen_step;
                }
            }

            // Canvas border
            ui.painter().rect_stroke(
                canvas_rect,
                0.0,
                Stroke::new(1.0_f32, Color32::from_gray(110)),
                egui::StrokeKind::Outside,
            );

            // Coordinate helper
            let to_canvas = |screen_pos: Pos2| -> Pos2 {
                Pos2::new(
                    (screen_pos.x - canvas_rect.left()) / self.zoom,
                    (screen_pos.y - canvas_rect.top()) / self.zoom,
                )
            };

            // Handle primary pointer interaction directly with dirty-rect updates (low latency!)
            let pointer_pos = response.interact_pointer_pos();
            match self.tool {
                ToolKind::Brush | ToolKind::Eraser => {
                    let erase = self.tool == ToolKind::Eraser;
                    if response.drag_started_by(egui::PointerButton::Primary)
                        && let Some(pos) = pointer_pos
                    {
                        let cp = to_canvas(pos);
                        if cp.x >= 0.0 && cp.y >= 0.0 && cp.x < cw && cp.y < ch {
                            self.engine.push_undo_snapshot();
                            if let Some(active) = self.engine.active.as_mut()
                                && let Some(layer) = active.current_layer_mut()
                                && let Some(rect) = layer.stamp_brush(
                                    cp.x,
                                    cp.y,
                                    self.brush_size * 0.5,
                                    self.brush_color,
                                    self.brush_opacity,
                                    self.brush_hardness,
                                    erase,
                                )
                            {
                                active.mark_dirty_rect(rect);
                            }
                            self.is_painting = true;
                            self.last_paint_pos = Some(cp);
                        }
                    } else if response.dragged_by(egui::PointerButton::Primary)
                        && self.is_painting
                        && let Some(pos) = pointer_pos
                    {
                        let cp = to_canvas(pos);
                        let prev = self.last_paint_pos.unwrap_or(cp);
                        if let Some(active) = self.engine.active.as_mut()
                            && let Some(layer) = active.current_layer_mut()
                            && let Some(rect) = layer.draw_stroke(
                                prev.x,
                                prev.y,
                                cp.x,
                                cp.y,
                                self.brush_size * 0.5,
                                self.brush_color,
                                self.brush_opacity,
                                self.brush_hardness,
                                erase,
                            )
                        {
                            active.mark_dirty_rect(rect);
                        }
                        self.last_paint_pos = Some(cp);
                    } else if response.clicked_by(egui::PointerButton::Primary)
                        && let Some(pos) = pointer_pos
                    {
                        let cp = to_canvas(pos);
                        if cp.x >= 0.0 && cp.y >= 0.0 && cp.x < cw && cp.y < ch {
                            self.engine.push_undo_snapshot();
                            if let Some(active) = self.engine.active.as_mut()
                                && let Some(layer) = active.current_layer_mut()
                                && let Some(rect) = layer.stamp_brush(
                                    cp.x,
                                    cp.y,
                                    self.brush_size * 0.5,
                                    self.brush_color,
                                    self.brush_opacity,
                                    self.brush_hardness,
                                    erase,
                                )
                            {
                                active.mark_dirty_rect(rect);
                            }
                        }
                    }
                    if response.drag_stopped() {
                        self.is_painting = false;
                        self.last_paint_pos = None;
                    }
                }
                ToolKind::Fill => {
                    if response.clicked_by(egui::PointerButton::Primary)
                        && let Some(pos) = pointer_pos
                    {
                        let cp = to_canvas(pos);
                        if cp.x >= 0.0 && cp.y >= 0.0 && cp.x < cw && cp.y < ch {
                            self.engine.push_undo_snapshot();
                            if let Some(active) = self.engine.active.as_mut()
                                && let Some(layer) = active.current_layer_mut()
                            {
                                let count = layer.flood_fill(
                                    cp.x as u32,
                                    cp.y as u32,
                                    self.brush_color,
                                    self.fill_tolerance,
                                );
                                if count > 0 {
                                    active.mark_dirty();
                                    self.force_full_upload = true;
                                }
                            }
                        }
                    }
                }
                ToolKind::Eyedropper => {
                    if response.clicked_by(egui::PointerButton::Primary)
                        && let Some(pos) = pointer_pos
                    {
                        let cp = to_canvas(pos);
                        if cp.x >= 0.0
                            && cp.y >= 0.0
                            && cp.x < cw
                            && cp.y < ch
                            && let Some(active) = self.engine.active.as_mut()
                        {
                            let w = active.meta.width as usize;
                            let buf = active.composite();
                            let idx = (cp.y as usize * w + cp.x as usize) * 4;
                            if idx + 3 < buf.len() {
                                self.brush_color = [buf[idx], buf[idx + 1], buf[idx + 2], 255];
                                self.set_status(
                                    format!(
                                        "Picked color #{:02X}{:02X}{:02X}",
                                        self.brush_color[0],
                                        self.brush_color[1],
                                        self.brush_color[2]
                                    ),
                                    false,
                                );
                            }
                        }
                    }
                }
                ToolKind::Rect | ToolKind::Ellipse => {
                    if response.drag_started_by(egui::PointerButton::Primary)
                        && let Some(pos) = pointer_pos
                    {
                        self.shape_start = Some(to_canvas(pos));
                        self.shape_current = Some(to_canvas(pos));
                    } else if response.dragged_by(egui::PointerButton::Primary)
                        && let Some(pos) = pointer_pos
                    {
                        self.shape_current = Some(to_canvas(pos));
                    }
                    if let (Some(s), Some(e)) = (self.shape_start, self.shape_current) {
                        let sr = Rect::from_two_pos(
                            canvas_rect.left_top() + s.to_vec2() * self.zoom,
                            canvas_rect.left_top() + e.to_vec2() * self.zoom,
                        );
                        let preview_color = Color32::from_rgba_unmultiplied(
                            self.brush_color[0],
                            self.brush_color[1],
                            self.brush_color[2],
                            180,
                        );
                        if self.tool == ToolKind::Rect {
                            ui.painter().rect_stroke(
                                sr,
                                0.0,
                                Stroke::new(2.0_f32, preview_color),
                                egui::StrokeKind::Middle,
                            );
                        } else {
                            ui.painter().circle_stroke(
                                sr.center(),
                                sr.width().min(sr.height()) * 0.5,
                                Stroke::new(2.0_f32, preview_color),
                            );
                        }
                    }
                    if response.drag_stopped()
                        && let (Some(s), Some(e)) =
                            (self.shape_start.take(), self.shape_current.take())
                    {
                        self.engine.push_undo_snapshot();
                        if let Some(active) = self.engine.active.as_mut()
                            && let Some(layer) = active.current_layer_mut()
                        {
                            let stroke_w = self.brush_size.max(1.0) as u32;
                            if self.tool == ToolKind::Rect {
                                layer.draw_rect(
                                    s.x as i32,
                                    s.y as i32,
                                    e.x as i32,
                                    e.y as i32,
                                    self.brush_color,
                                    self.shape_filled,
                                    stroke_w,
                                );
                            } else {
                                layer.draw_ellipse(
                                    s.x as i32,
                                    s.y as i32,
                                    e.x as i32,
                                    e.y as i32,
                                    self.brush_color,
                                    self.shape_filled,
                                    stroke_w,
                                );
                            }
                            active.mark_dirty();
                            self.force_full_upload = true;
                        }
                    }
                }
            }

            // Brush cursor preview
            if matches!(self.tool, ToolKind::Brush | ToolKind::Eraser)
                && let Some(hover) = response.hover_pos()
                && canvas_rect.contains(hover)
            {
                let radius = (self.brush_size * 0.5 * self.zoom).max(2.0);
                ui.painter().circle_stroke(
                    hover,
                    radius,
                    Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 200)),
                );
            }
        });
    }

    fn render_grouped_tool_icons(&mut self, ui: &mut egui::Ui) {
        let btn_size = Vec2::splat(36.0);
        let paint_active = matches!(self.tool, ToolKind::Brush | ToolKind::Eraser);
        let shapes_active = matches!(self.tool, ToolKind::Rect | ToolKind::Ellipse);

        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);

            // 1. Paint group (Brush / Eraser) with hover/click popup
            let (paint_rect, paint_resp) = ui.allocate_exact_size(btn_size, Sense::click());
            let paint_resp = paint_resp
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text("Paint tools (Brush / Eraser)");
            draw_tool_button_bg(ui, paint_rect, paint_active, paint_resp.hovered());
            draw_tool_icon(ui.painter(), paint_rect, self.last_paint_tool, paint_active);
            draw_group_chevron(ui.painter(), paint_rect);

            if paint_resp.clicked() {
                self.select_tool(self.last_paint_tool);
                self.paint_menu_open = !self.paint_menu_open;
                self.shapes_menu_open = false;
            } else if paint_resp.hovered() {
                self.paint_menu_open = true;
                self.shapes_menu_open = false;
            }

            // 2. Fill bucket icon
            let fill_active = self.tool == ToolKind::Fill;
            let (fill_rect, fill_resp) = ui.allocate_exact_size(btn_size, Sense::click());
            let fill_resp = fill_resp
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text("Fill (G)");
            draw_tool_button_bg(ui, fill_rect, fill_active, fill_resp.hovered());
            draw_tool_icon(ui.painter(), fill_rect, ToolKind::Fill, fill_active);
            if fill_resp.clicked() {
                self.select_tool(ToolKind::Fill);
                self.paint_menu_open = false;
                self.shapes_menu_open = false;
            }

            // 3. Eyedropper icon
            let pick_active = self.tool == ToolKind::Eyedropper;
            let (pick_rect, pick_resp) = ui.allocate_exact_size(btn_size, Sense::click());
            let pick_resp = pick_resp
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text("Eyedropper (I)");
            draw_tool_button_bg(ui, pick_rect, pick_active, pick_resp.hovered());
            draw_tool_icon(ui.painter(), pick_rect, ToolKind::Eyedropper, pick_active);
            if pick_resp.clicked() {
                self.select_tool(ToolKind::Eyedropper);
                self.paint_menu_open = false;
                self.shapes_menu_open = false;
            }

            // 4. Shapes group (Rectangle / Ellipse) with hover/click popup
            let (shape_rect, shape_resp) = ui.allocate_exact_size(btn_size, Sense::click());
            let shape_resp = shape_resp
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text("Shapes (Rectangle / Ellipse)");
            draw_tool_button_bg(ui, shape_rect, shapes_active, shape_resp.hovered());
            draw_tool_icon(ui.painter(), shape_rect, self.last_shape_tool, shapes_active);
            draw_group_chevron(ui.painter(), shape_rect);

            if shape_resp.clicked() {
                self.select_tool(self.last_shape_tool);
                self.shapes_menu_open = !self.shapes_menu_open;
                self.paint_menu_open = false;
            } else if shape_resp.hovered() {
                self.shapes_menu_open = true;
                self.paint_menu_open = false;
            }
        });

        // Submenu strip when Paint group is hovered/open
        if self.paint_menu_open {
            ui.add_space(4.0);
            let group_resp = egui::Frame::group(ui.style())
                .inner_margin(egui::Margin::same(6))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if ui
                            .selectable_label(self.tool == ToolKind::Brush, "Brush (B)")
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .clicked()
                        {
                            self.select_tool(ToolKind::Brush);
                            self.paint_menu_open = false;
                        }
                        if ui
                            .selectable_label(self.tool == ToolKind::Eraser, "Eraser (E)")
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .clicked()
                        {
                            self.select_tool(ToolKind::Eraser);
                            self.paint_menu_open = false;
                        }
                    });
                });
            if !group_resp.response.hovered() && !paint_active {
                // Keep open briefly only while interacting inside
            }
        }

        // Submenu strip when Shapes group is hovered/open
        if self.shapes_menu_open {
            ui.add_space(4.0);
            egui::Frame::group(ui.style())
                .inner_margin(egui::Margin::same(6))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if ui
                            .selectable_label(self.tool == ToolKind::Rect, "Rect (R)")
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .clicked()
                        {
                            self.select_tool(ToolKind::Rect);
                            self.shapes_menu_open = false;
                        }
                        if ui
                            .selectable_label(self.tool == ToolKind::Ellipse, "Ellipse (O)")
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .clicked()
                        {
                            self.select_tool(ToolKind::Ellipse);
                            self.shapes_menu_open = false;
                        }
                    });
                });
        }
    }

    fn render_layers_tab(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            if ui.small_button("+ Add").clicked() {
                if let Err(e) = self.engine.add_layer(None) {
                    self.set_status(e.to_string(), true);
                } else {
                    self.force_full_upload = true;
                }
            }
            if ui.small_button("Duplicate").clicked() {
                if let Err(e) = self.engine.duplicate_active_layer() {
                    self.set_status(e.to_string(), true);
                } else {
                    self.force_full_upload = true;
                }
            }
            if ui.small_button("Delete").clicked() {
                if let Err(e) = self.engine.delete_active_layer() {
                    self.set_status(e.to_string(), true);
                } else {
                    self.force_full_upload = true;
                }
            }
            if ui.small_button("Clear").clicked() {
                if let Err(e) = self.engine.clear_active_layer() {
                    self.set_status(e.to_string(), true);
                } else {
                    self.force_full_upload = true;
                }
            }
        });

        ui.add_space(6.0);
        let Some(active) = self.engine.active.as_mut() else {
            return;
        };

        // Opacity slider for active layer
        if let Some(cur) = active.layers.get_mut(active.active_layer) {
            let mut op = cur.opacity;
            if ui
                .add(egui::Slider::new(&mut op, 0.0..=1.0).text("Opacity"))
                .changed()
            {
                cur.opacity = op;
                active.mark_dirty();
                self.force_full_upload = true;
            }
        }

        ui.add_space(6.0);
        ui.separator();

        let count = active.layers.len();
        let mut move_req: Option<(usize, usize)> = None;

        egui::ScrollArea::vertical().show(ui, |ui| {
            // Render top layer first (reverse order)
            for idx in (0..count).rev() {
                let is_active = idx == active.active_layer;
                let frame = egui::Frame::group(ui.style()).fill(if is_active {
                    ui.visuals().selection.bg_fill
                } else {
                    ui.visuals().faint_bg_color
                });

                frame.show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let mut vis = active.layers[idx].visible;
                        if ui.checkbox(&mut vis, "").changed() {
                            active.layers[idx].visible = vis;
                            active.mark_dirty();
                            self.force_full_upload = true;
                        }

                        if let Some((edit_idx, ref mut draft)) = self.editing_layer_name
                            && edit_idx == idx
                        {
                            let resp =
                                ui.add(egui::TextEdit::singleline(draft).desired_width(120.0));
                            if resp.lost_focus() {
                                if !draft.trim().is_empty() {
                                    active.layers[idx].name = draft.trim().to_string();
                                    active.dirty = true;
                                }
                                self.editing_layer_name = None;
                            }
                        } else {
                            let label = ui.selectable_label(is_active, &active.layers[idx].name);
                            if label.clicked() {
                                active.active_layer = idx;
                            }
                            if label.double_clicked() {
                                self.editing_layer_name =
                                    Some((idx, active.layers[idx].name.clone()));
                            }
                        }

                        // Only show reorder arrows when multiple layers exist and the move is valid.
                        if count > 1 {
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if idx > 0
                                        && ui
                                            .small_button("↓")
                                            .on_hover_text("Move layer down")
                                            .clicked()
                                    {
                                        move_req = Some((idx, idx - 1));
                                    }
                                    if idx + 1 < count
                                        && ui
                                            .small_button("↑")
                                            .on_hover_text("Move layer up")
                                            .clicked()
                                    {
                                        move_req = Some((idx, idx + 1));
                                    }
                                },
                            );
                        }
                    });
                });
                ui.add_space(4.0);
            }
        });

        if let Some((from, to)) = move_req
            && self.engine.move_layer(from, to).is_ok()
        {
            self.force_full_upload = true;
        }
    }

    fn render_adjustments_tab(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new("Live Adjustments (Active Layer)").strong());
        ui.label(
            RichText::new("Changes preview instantly on the canvas.")
                .weak()
                .size(11.5),
        );
        ui.add_space(8.0);

        let mut changed = false;
        changed |= ui
            .add(egui::Slider::new(&mut self.adjustments.brightness, -100.0..=100.0).text("Bright"))
            .changed();
        changed |= ui
            .add(egui::Slider::new(&mut self.adjustments.contrast, -100.0..=100.0).text("Contrast"))
            .changed();
        changed |= ui
            .add(egui::Slider::new(&mut self.adjustments.saturation, -100.0..=100.0).text("Sat"))
            .changed();
        changed |= ui
            .checkbox(&mut self.adjustments.grayscale, "Grayscale")
            .changed();
        changed |= ui
            .checkbox(&mut self.adjustments.invert, "Invert Colors")
            .changed();

        ui.add_space(12.0);
        ui.separator();
        ui.label(RichText::new("Live Filters").strong());
        ui.add_space(6.0);
        changed |= ui
            .add(egui::Slider::new(&mut self.blur_radius, 0..=8).text("Blur"))
            .changed();

        if changed {
            let adj = self.adjustments.clone();
            self.engine.update_live_preview(&adj, self.blur_radius);
            self.force_full_upload = true;
        }

        let has_preview = !self.adjustments.is_neutral() || self.blur_radius > 0;
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(has_preview, egui::Button::new(RichText::new("Commit").strong()))
                .clicked()
            {
                self.engine.commit_live_preview();
                self.adjustments = Adjustments::default();
                self.blur_radius = 0;
                self.force_full_upload = true;
                self.set_status("Adjustments committed", false);
            }
            if ui
                .add_enabled(has_preview, egui::Button::new("Reset"))
                .clicked()
            {
                self.engine.cancel_live_preview();
                self.adjustments = Adjustments::default();
                self.blur_radius = 0;
                self.force_full_upload = true;
                self.set_status("Preview reset", false);
            }
        });

        ui.add_space(14.0);
        ui.separator();
        ui.label(RichText::new("Transform").strong());
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button("Flip H").clicked() {
                self.engine.cancel_live_preview();
                self.adjustments = Adjustments::default();
                self.blur_radius = 0;
                if self.engine.flip_active_layer_horizontal().is_ok() {
                    self.force_full_upload = true;
                }
            }
            if ui.button("Flip V").clicked() {
                self.engine.cancel_live_preview();
                self.adjustments = Adjustments::default();
                self.blur_radius = 0;
                if self.engine.flip_active_layer_vertical().is_ok() {
                    self.force_full_upload = true;
                }
            }
        });
    }

    fn render_status_bar(&self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("status_bar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                let color = if self.status_is_error {
                    Color32::from_rgb(239, 68, 68)
                } else {
                    ui.visuals().text_color()
                };
                ui.colored_label(color, RichText::new(&self.status_message).size(12.0));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(saved) = &self.last_saved_label {
                        ui.colored_label(
                            Color32::from_rgb(34, 197, 94),
                            RichText::new(saved).size(12.0),
                        );
                    }
                });
            });
        });
    }

    fn render_dialogs(&mut self, ctx: &egui::Context) {
        let dialog = self.dialog.clone();
        match dialog {
            Dialog::None => {}
            Dialog::ConfirmCloseProject { then_exit_app } => {
                egui::Window::new("Confirm Close Project")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                    .show(ctx, |ui| {
                        let name = self
                            .engine
                            .check_project()
                            .map(|m| m.name.clone())
                            .unwrap_or_else(|| "current project".into());
                        ui.label(format!("Are you sure you want to close \"{name}\"?"));
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            if ui.button(RichText::new("Continue").strong()).clicked() {
                                self.dialog = Dialog::SavePrompt { then_exit_app };
                            }
                            if ui.button("Cancel").clicked() {
                                self.dialog = Dialog::None;
                            }
                        });
                    });
            }
            Dialog::SavePrompt { then_exit_app } => {
                egui::Window::new("Save Changes?")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                    .show(ctx, |ui| {
                        ui.label("Do you want to save your project before closing?");
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            if ui.button(RichText::new("Save & Close").strong()).clicked() {
                                self.dialog = Dialog::None;
                                self.perform_retire_project(true, then_exit_app, ctx);
                            }
                            if ui.button("Don't Save").clicked() {
                                self.dialog = Dialog::None;
                                self.perform_retire_project(false, then_exit_app, ctx);
                            }
                            if ui.button("Cancel").clicked() {
                                self.dialog = Dialog::None;
                            }
                        });
                    });
            }
            Dialog::ConfirmCloseApp => {
                egui::Window::new("Close Photorust?")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                    .show(ctx, |ui| {
                        ui.label("Are you sure you want to exit Photorust?");
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            if ui.button(RichText::new("Confirm Close").strong()).clicked() {
                                if self.engine.check_project().is_some() {
                                    self.dialog = Dialog::ConfirmCloseProject {
                                        then_exit_app: true,
                                    };
                                } else {
                                    self.dialog = Dialog::None;
                                    self.perform_stop_engine_and_exit(ctx);
                                }
                            }
                            if ui.button("Cancel").clicked() {
                                self.dialog = Dialog::None;
                            }
                        });
                    });
            }
            Dialog::DeleteProject { id, name } => {
                egui::Window::new("Delete Project")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                    .show(ctx, |ui| {
                        ui.label(format!(
                            "Permanently delete \"{name}\"? This cannot be undone."
                        ));
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            if ui
                                .button(
                                    RichText::new("Delete")
                                        .color(Color32::from_rgb(239, 68, 68))
                                        .strong(),
                                )
                                .clicked()
                            {
                                match self.engine.projects.delete_project(&id) {
                                    Ok(()) => {
                                        self.refresh_projects();
                                        self.set_status(format!("Deleted \"{name}\""), false);
                                    }
                                    Err(e) => self.set_status(e.to_string(), true),
                                }
                                self.dialog = Dialog::None;
                            }
                            if ui.button("Cancel").clicked() {
                                self.dialog = Dialog::None;
                            }
                        });
                    });
            }
            Dialog::RenameProject { id, mut name } => {
                egui::Window::new("Rename Project")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                    .show(ctx, |ui| {
                        ui.add(egui::TextEdit::singleline(&mut name).desired_width(260.0));
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            if ui.button(RichText::new("Rename").strong()).clicked() {
                                if !name.trim().is_empty() {
                                    match self.engine.projects.rename_project(&id, &name) {
                                        Ok(_) => {
                                            self.refresh_projects();
                                            self.set_status("Project renamed", false);
                                        }
                                        Err(e) => self.set_status(e.to_string(), true),
                                    }
                                }
                                self.dialog = Dialog::None;
                            } else {
                                self.dialog = Dialog::RenameProject {
                                    id: id.clone(),
                                    name: name.clone(),
                                };
                            }
                            if ui.button("Cancel").clicked() {
                                self.dialog = Dialog::None;
                            }
                        });
                    });
            }
        }
    }
}

impl eframe::App for PhotoRustApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            if matches!(self.dialog, Dialog::None) {
                self.dialog = Dialog::ConfirmCloseApp;
            }
        }

        self.poll_file_dialog(ctx);
        self.handle_shortcuts(ctx);

        match self.screen {
            Screen::Projects => self.render_projects_screen(ctx),
            Screen::CanvasPicker => self.render_canvas_picker(ctx),
            Screen::Editor => self.render_editor_screen(ctx),
        }

        self.render_dialogs(ctx);
    }
}

fn apply_theme(ctx: &egui::Context, dark: bool) {
    if dark {
        ctx.set_visuals(egui::Visuals::dark());
    } else {
        ctx.set_visuals(egui::Visuals::light());
    }
}

fn draw_tool_button_bg(ui: &egui::Ui, rect: Rect, active: bool, hovered: bool) {
    let fill = if active {
        ui.visuals().selection.bg_fill
    } else if hovered {
        ui.visuals().widgets.hovered.bg_fill
    } else {
        ui.visuals().faint_bg_color
    };
    let stroke_color = if active {
        Color32::from_rgb(56, 189, 248)
    } else {
        ui.visuals().widgets.noninteractive.bg_stroke.color
    };
    ui.painter().rect_filled(rect, 6.0, fill);
    ui.painter().rect_stroke(
        rect,
        6.0,
        Stroke::new(if active { 1.5_f32 } else { 1.0_f32 }, stroke_color),
        egui::StrokeKind::Inside,
    );
}

fn draw_group_chevron(painter: &egui::Painter, rect: Rect) {
    let c = Pos2::new(rect.right() - 5.0, rect.bottom() - 5.0);
    let pts = vec![
        Pos2::new(c.x - 3.5, c.y + 1.5),
        Pos2::new(c.x + 1.5, c.y + 1.5),
        Pos2::new(c.x + 1.5, c.y - 3.5),
    ];
    painter.add(egui::Shape::convex_polygon(
        pts,
        Color32::from_gray(190),
        Stroke::NONE,
    ));
}

fn draw_tool_icon(painter: &egui::Painter, rect: Rect, tool: ToolKind, active: bool) {
    let col = if active {
        Color32::WHITE
    } else {
        Color32::from_gray(205)
    };
    let s = Stroke::new(1.8_f32, col);
    let c = rect.center();

    match tool {
        ToolKind::Brush => {
            // Diagonal brush handle + tip
            painter.line_segment([c + Vec2::new(-7.0, 7.0), c + Vec2::new(6.0, -6.0)], Stroke::new(2.6_f32, col));
            painter.circle_filled(c + Vec2::new(-6.5, 6.5), 3.0, col);
        }
        ToolKind::Eraser => {
            // Tilted eraser block
            let pts = vec![
                c + Vec2::new(-8.0, 2.0),
                c + Vec2::new(1.0, -7.0),
                c + Vec2::new(8.0, 0.0),
                c + Vec2::new(-1.0, 9.0),
            ];
            painter.add(egui::Shape::closed_line(pts, s));
        }
        ToolKind::Fill => {
            // Paint bucket body + droplet
            let bucket = vec![
                c + Vec2::new(-7.0, 0.0),
                c + Vec2::new(0.0, -7.0),
                c + Vec2::new(7.0, 0.0),
                c + Vec2::new(0.0, 7.0),
            ];
            painter.add(egui::Shape::closed_line(bucket, s));
            painter.circle_filled(c + Vec2::new(7.5, 6.5), 2.5, col);
        }
        ToolKind::Eyedropper => {
            // Pipette diagonal line + bulb
            painter.line_segment([c + Vec2::new(-7.0, 7.0), c + Vec2::new(5.0, -5.0)], s);
            painter.circle_filled(c + Vec2::new(6.0, -6.0), 3.2, col);
        }
        ToolKind::Rect => {
            let r = Rect::from_center_size(c, Vec2::new(16.0, 12.0));
            painter.rect_stroke(r, 1.0, s, egui::StrokeKind::Inside);
        }
        ToolKind::Ellipse => {
            painter.circle_stroke(c, 7.5, s);
        }
    }
}

fn draw_checkerboard(painter: &egui::Painter, rect: Rect, tile: f32) {
    let light = Color32::from_gray(205);
    let dark = Color32::from_gray(165);
    painter.rect_filled(rect, 0.0, light);

    let cols = (rect.width() / tile).ceil() as i32;
    let rows = (rect.height() / tile).ceil() as i32;
    for r in 0..rows {
        for c in 0..cols {
            if (r + c) % 2 == 1 {
                let min = Pos2::new(rect.left() + c as f32 * tile, rect.top() + r as f32 * tile);
                let max = Pos2::new(
                    (min.x + tile).min(rect.right()),
                    (min.y + tile).min(rect.bottom()),
                );
                painter.rect_filled(Rect::from_min_max(min, max), 0.0, dark);
            }
        }
    }
}

fn extract_partial_image(full_rgba: &[u8], full_w: usize, rect: DirtyRect) -> ColorImage {
    let pw = rect.width() as usize;
    let ph = rect.height() as usize;
    let mut pixels = Vec::with_capacity(pw * ph * 4);
    for y in rect.y0..=rect.y1 {
        let start = ((y as usize) * full_w + rect.x0 as usize) * 4;
        let end = start + pw * 4;
        if end <= full_rgba.len() {
            pixels.extend_from_slice(&full_rgba[start..end]);
        }
    }
    ColorImage::from_rgba_unmultiplied([pw, ph], &pixels)
}

fn run_open_dialog() -> Option<PathBuf> {
    let start_dir = dirs::picture_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."));

    // Prefer native KDE kdialog (installed on this system), fallback to zenity if present.
    if let Ok(out) = Command::new("kdialog")
        .arg("--getopenfilename")
        .arg(&start_dir)
        .arg("Images (*.png *.jpg *.jpeg)")
        .arg("--title")
        .arg("Import Image")
        .output()
        && out.status.success()
    {
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !s.is_empty() {
            return Some(PathBuf::from(s));
        }
    }

    if let Ok(out) = Command::new("zenity")
        .arg("--file-selection")
        .arg("--title=Import Image")
        .arg("--file-filter=Images | *.png *.jpg *.jpeg")
        .output()
        && out.status.success()
    {
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !s.is_empty() {
            return Some(PathBuf::from(s));
        }
    }

    None
}

fn run_save_dialog(start_path: &PathBuf) -> Option<PathBuf> {
    if let Ok(out) = Command::new("kdialog")
        .arg("--getsavefilename")
        .arg(start_path)
        .arg("PNG Image (*.png);;JPEG Image (*.jpg *.jpeg)")
        .arg("--title")
        .arg("Export Image")
        .output()
        && out.status.success()
    {
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !s.is_empty() {
            return Some(PathBuf::from(s));
        }
    }

    if let Ok(out) = Command::new("zenity")
        .arg("--file-selection")
        .arg("--save")
        .arg("--confirm-overwrite")
        .arg("--title=Export Image")
        .arg(format!("--filename={}", start_path.display()))
        .output()
        && out.status.success()
    {
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !s.is_empty() {
            return Some(PathBuf::from(s));
        }
    }

    None
}
