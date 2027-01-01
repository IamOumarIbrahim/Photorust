//! The home screen: sidebar, suggestions banner and the saved projects.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use eframe::egui::{
    self, Align2, Color32, ColorImage, CursorIcon, FontId, Pos2, Rect, RichText, Sense, Stroke, TextureHandle,
    TextureOptions, Vec2,
};

use super::{Dialog, FileDialogKind, PhotoRustApp, Screen, apply_photoshop_theme, draw_checkerboard};
use crate::canvas::composite_layers;
use crate::projects::ProjectMeta;

const BLUE: Color32 = Color32::from_rgb(20, 115, 230);
const TILE: Vec2 = Vec2::new(150.0, 180.0);

/// Banner cards: title and text, each about something the app really does.
const TIPS: [(&str, &str); 3] = [
    ("Move part of a photo", "Press M and drag a box, then press V and drag the pixels. Hold Alt to copy them."),
    ("Crop to any ratio", "Press C, pick a ratio, drag the box and press Enter. Ctrl+Z brings the picture back."),
    ("Add a drop shadow", "Double-click a layer row to open Layer Style, then turn on Drop Shadow."),
];

const SHORTCUTS: [(&str, &str); 12] = [
    ("V", "Move"),
    ("M", "Marquee selection"),
    ("C", "Crop"),
    ("B / E", "Brush / Eraser"),
    ("Alt + drag", "Brush size and hardness"),
    ("G", "Fill bucket"),
    ("I", "Eyedropper"),
    ("R / O", "Rectangle / Ellipse"),
    ("Space + drag", "Pan"),
    ("Ctrl+T", "Free Transform"),
    ("Ctrl+A / Ctrl+D", "Select all / Deselect"),
    ("Ctrl+S", "Save"),
];

#[derive(Default, PartialEq, Clone, Copy)]
enum Page {
    #[default]
    Home,
    Learn,
    Files,
    Deleted,
}

#[derive(Default, PartialEq, Clone, Copy)]
enum Sort {
    #[default]
    Recent,
    Name,
    Size,
}

impl Sort {
    const ALL: [(Sort, &'static str); 3] = [(Sort::Recent, "Recent"), (Sort::Name, "Name"), (Sort::Size, "Size")];
}

#[derive(Default)]
pub(super) struct HomeState {
    page: Page,
    sort: Sort,
    reversed: bool,
    list_view: bool,
    hide_suggestions: bool,
    tip: usize,
    /// Project waiting for a second click on "Delete forever".
    purge: Option<String>,
    /// Preview per project id, remembered with the save it was made from.
    previews: HashMap<String, (DateTime<Utc>, Option<TextureHandle>)>,
}

/// How long ago `then` was, in words.
pub(super) fn ago(then: DateTime<Utc>, now: DateTime<Utc>) -> String {
    let seconds = (now - then).num_seconds().max(0);
    let (count, unit) = match seconds {
        0..60 => return "just now".into(),
        60..3600 => (seconds / 60, "minute"),
        3600..86400 => (seconds / 3600, "hour"),
        _ => (seconds / 86400, "day"),
    };
    format!("{count} {unit}{} ago", if count == 1 { "" } else { "s" })
}

#[derive(Clone)]
enum Choice {
    Open(String),
    Rename(String, String),
    Delete(String, String),
}

fn tile_menu(ui: &mut egui::Ui, p: &ProjectMeta, choice: &mut Option<Choice>) {
    for (label, picked) in [
        ("Open", Choice::Open(p.id.clone())),
        ("Rename…", Choice::Rename(p.id.clone(), p.name.clone())),
        ("Delete…", Choice::Delete(p.id.clone(), p.name.clone())),
    ] {
        if ui.button(label).clicked() {
            *choice = Some(picked);
            ui.close_menu();
        }
    }
}

/// A full-width sidebar row. Rows for features that do not exist are greyed out.
fn nav(ui: &mut egui::Ui, label: &str, selected: bool, available: bool) -> bool {
    let sense = if available { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), sense);
    let v = ui.visuals();
    let color = if available { v.strong_text_color() } else { v.weak_text_color() };
    if selected || (available && resp.hovered()) {
        ui.painter().rect_filled(rect, 6.0, v.faint_bg_color);
    }
    ui.painter().text(rect.left_center() + Vec2::new(12.0, 0.0), Align2::LEFT_CENTER, label, FontId::proportional(13.5), color);
    if available {
        resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
    } else {
        resp.on_hover_text(format!("{label}: not available yet"));
        false
    }
}

/// One CC0 photo per tip; sources are in assets/banner/CREDITS.md.
const BANNERS: [&[u8]; 3] = [
    include_bytes!("../assets/banner/move.jpg"),
    include_bytes!("../assets/banner/crop.jpg"),
    include_bytes!("../assets/banner/shadow.jpg"),
];

/// Fills `r` with the photo, cropping whatever does not fit its shape.
fn banner_art(p: &egui::Painter, r: Rect, tip: usize) {
    let id = egui::Id::new(("banner", tip));
    let ctx = p.ctx().clone();
    let texture = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)).or_else(|| {
        let picture = image::load_from_memory(BANNERS[tip]).ok()?.to_rgba8();
        let size = [picture.width() as usize, picture.height() as usize];
        let colours = egui::ColorImage::from_rgba_unmultiplied(size, picture.as_raw());
        let handle = ctx.load_texture(format!("banner{tip}"), colours, egui::TextureOptions::LINEAR);
        ctx.data_mut(|d| d.insert_temp(id, handle.clone()));
        Some(handle)
    });
    let Some(texture) = texture else {
        return;
    };
    let picture = texture.size_vec2();
    let scale = (r.width() / picture.x).max(r.height() / picture.y);
    let shown = Vec2::new(r.width() / (picture.x * scale), r.height() / (picture.y * scale));
    let uv = Rect::from_center_size(Pos2::new(0.5, 0.5), shown);
    p.image(texture.id(), r, uv, Color32::WHITE);
}

impl PhotoRustApp {
    pub(super) fn new_file(&mut self) {
        self.canvas_error = None;
        self.new_name = format!("Project {}", self.projects_cache.len() + 1);
        self.screen = Screen::CanvasPicker;
    }

    pub(super) fn render_projects_screen(&mut self, ctx: &egui::Context) {
        self.load_one_preview(ctx);
        let dark = self.layout.dark_mode;
        let back = Color32::from_gray(if dark { 30 } else { 245 });
        let frame = egui::Frame::new().fill(back);

        egui::TopBottomPanel::top("home_header")
            .frame(frame.inner_margin(egui::Margin::symmetric(14, 8)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let (logo, _) = ui.allocate_exact_size(Vec2::new(34.0, 32.0), Sense::hover());
                    ui.painter().rect_filled(logo, 7.0, Color32::from_rgb(90, 38, 20));
                    ui.painter().text(logo.center(), Align2::CENTER_CENTER, "Pr", FontId::proportional(18.0), Color32::from_rgb(255, 170, 110));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Quit").clicked() {
                            self.dialog = Dialog::ConfirmCloseApp;
                        }
                        if ui.button(if dark { "Light" } else { "Dark" }).clicked() {
                            self.layout.dark_mode = !dark;
                            apply_photoshop_theme(ctx, !dark);
                            if let Err(e) = self.engine.config_store.save_layout_config(&self.layout) {
                                self.set_status(format!("Failed to save setting: {e}"), true);
                            }
                        }
                        if ui.button("Refresh").clicked() {
                            self.home.previews.clear();
                            self.refresh_projects();
                        }
                    });
                });
            });

        if self.layout.show_status_bar {
            self.render_status_bar(ctx);
        }

        egui::SidePanel::left("home_nav")
            .resizable(false)
            .exact_width(190.0)
            .frame(frame.inner_margin(egui::Margin::symmetric(12, 16)))
            .show(ctx, |ui| self.home_sidebar(ui));

        egui::CentralPanel::default()
            .frame(frame.inner_margin(egui::Margin::symmetric(24, 12)))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    if self.home.page == Page::Learn {
                        ui.heading("Keyboard shortcuts");
                        ui.add_space(10.0);
                        egui::Grid::new("shortcuts").num_columns(2).spacing([40.0, 8.0]).striped(true).show(ui, |ui| {
                            for (keys, what) in SHORTCUTS {
                                ui.label(RichText::new(keys).strong());
                                ui.label(what);
                                ui.end_row();
                            }
                        });
                        return;
                    }
                    if self.home.page == Page::Deleted {
                        self.deleted(ui);
                        return;
                    }
                    if self.home.page == Page::Home {
                        self.suggestions(ui);
                    }
                    self.recent(ui, ctx);
                });
            });
    }

    fn home_sidebar(&mut self, ui: &mut egui::Ui) {
        let new = egui::Button::new(RichText::new("New file").strong().color(Color32::WHITE))
            .fill(BLUE)
            .corner_radius(16)
;
        if ui.add_sized(Vec2::new(96.0, 32.0), new).clicked() {
            self.new_file();
        }
        ui.add_space(6.0);
        if ui.add(egui::Button::new(RichText::new("Open").strong()).frame(false).min_size(Vec2::new(60.0, 28.0))).clicked() {
            self.open_native_file_dialog(FileDialogKind::Open);
        }
        ui.add_space(20.0);
        if nav(ui, "Home", self.home.page == Page::Home, true) {
            self.home.page = Page::Home;
        }
        if nav(ui, "Learn", self.home.page == Page::Learn, true) {
            self.home.page = Page::Learn;
        }
        ui.add_space(16.0);
        ui.label(RichText::new("FILES").weak().size(11.0));
        ui.add_space(4.0);
        if nav(ui, "Your files", self.home.page == Page::Files, true) {
            self.home.page = Page::Files;
        }
        if nav(ui, "Deleted", self.home.page == Page::Deleted, true) {
            self.home.page = Page::Deleted;
            self.home.purge = None;
        }
    }

    fn deleted(&mut self, ui: &mut egui::Ui) {
        ui.heading("Deleted");
        ui.add_space(10.0);
        let list = match self.engine.projects.read_deleted_list() {
            Ok(list) => list,
            Err(e) => {
                ui.label(format!("Could not read Deleted: {e}"));
                return;
            }
        };
        if list.is_empty() {
            ui.label(RichText::new("Nothing here.").weak());
        }
        for p in list.iter().rev() {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&p.name).strong());
                ui.label(RichText::new(format!("{} × {} px", p.width, p.height)).weak());
                let mut result = None;
                if ui.button("Restore").clicked() {
                    result = Some((self.engine.projects.restore_project(&p.id), "Restored"));
                }
                let armed = self.home.purge.as_ref() == Some(&p.id);
                let label = if armed { "Confirm: delete forever" } else { "Delete forever" };
                if ui.button(RichText::new(label).color(Color32::from_rgb(239, 68, 68))).clicked() {
                    if armed {
                        result = Some((self.engine.projects.purge_project(&p.id), "Deleted forever"));
                    } else {
                        self.home.purge = Some(p.id.clone());
                    }
                }
                match result {
                    Some((Ok(()), done)) => {
                        self.refresh_projects();
                        self.set_status(format!("{done}: \"{}\"", p.name), false);
                    }
                    Some((Err(e), _)) => self.set_status(e.to_string(), true),
                    None => {}
                }
            });
        }
    }

    fn suggestions(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Suggestions").strong().size(15.0));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = if self.home.hide_suggestions { "Show suggestions" } else { "Hide suggestions" };
                if ui.add(egui::Button::new(label).frame(false)).clicked() {
                    self.home.hide_suggestions = !self.home.hide_suggestions;
                }
            });
        });
        if self.home.hide_suggestions {
            ui.add_space(16.0);
            return;
        }
        ui.add_space(8.0);
        let (card, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 180.0), Sense::hover());
        let v = ui.visuals().clone();
        ui.painter().rect_filled(card, 6.0, Color32::from_gray(if v.dark_mode { 40 } else { 232 }));
        let art = Rect::from_min_max(Pos2::new(card.left() + card.width() * 0.6, card.top()), card.max);
        banner_art(&ui.painter().with_clip_rect(art), art, self.home.tip);

        let (title, text) = TIPS[self.home.tip];
        let words = Rect::from_min_max(card.min + Vec2::new(36.0, 22.0), Pos2::new(art.left() - 36.0, card.bottom() - 14.0));
        let mut learn = false;
        {
            let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(words));
            ui.label(RichText::new("Try this").weak().size(11.0));
            ui.add_space(14.0);
            ui.label(RichText::new(title).strong().size(17.0));
            ui.label(text);
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                learn |= ui.add(egui::Button::new("View shortcuts").corner_radius(14)).clicked();
                if ui.add(egui::Button::new("Next tip").frame(false)).clicked() {
                    self.home.tip = (self.home.tip + 1) % TIPS.len();
                }
            });
        }
        if learn {
            self.home.page = Page::Learn;
        }
        // Arrows at both ends and one dot per card.
        for (x, label, step) in [(card.left() + 14.0, "‹", TIPS.len() - 1), (card.right() - 14.0, "›", 1)] {
            let at = Rect::from_center_size(Pos2::new(x, card.center().y), Vec2::splat(22.0));
            let resp = ui.interact(at, ui.id().with(("tip", label)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            ui.painter().circle_filled(at.center(), 11.0, Color32::from_black_alpha(150));
            ui.painter().text(at.center(), Align2::CENTER_CENTER, label, FontId::proportional(18.0), Color32::WHITE);
            if resp.clicked() {
                self.home.tip = (self.home.tip + step) % TIPS.len();
            }
        }
        let (dots, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 18.0), Sense::hover());
        for i in 0..TIPS.len() {
            let color = if i == self.home.tip { v.strong_text_color() } else { v.weak_text_color().gamma_multiply(0.5) };
            ui.painter().circle_filled(dots.center() + Vec2::new((i as f32 - 1.0) * 12.0, 0.0), 3.0, color);
        }
        ui.add_space(14.0);
    }

    fn recent(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal(|ui| {
            let title = if self.home.page == Page::Files { "Your files" } else { "Recent" };
            ui.label(RichText::new(title).strong().size(15.0));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.selectable_label(!self.home.list_view, "Grid").clicked() {
                    self.home.list_view = false;
                }
                if ui.selectable_label(self.home.list_view, "List").clicked() {
                    self.home.list_view = true;
                }
            });
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Sort").weak());
            let current = Sort::ALL.iter().find(|s| s.0 == self.home.sort).map_or("", |s| s.1);
            egui::ComboBox::from_id_salt("home_sort").width(90.0).selected_text(current).show_ui(ui, |ui| {
                for (sort, label) in Sort::ALL {
                    ui.selectable_value(&mut self.home.sort, sort, label);
                }
            });
            if ui.button(if self.home.reversed { "⬆" } else { "⬇" }).on_hover_text("Reverse the order").clicked() {
                self.home.reversed = !self.home.reversed;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add(egui::TextEdit::singleline(&mut self.search_query).hint_text("Filter files by name").desired_width(220.0));
                ui.label(RichText::new("Filter").weak());
            });
        });
        ui.add_space(10.0);

        let query = self.search_query.trim().to_lowercase();
        let mut files: Vec<ProjectMeta> =
            self.projects_cache.iter().filter(|p| p.name.to_lowercase().contains(&query)).cloned().collect();
        match self.home.sort {
            Sort::Recent => files.sort_by_key(|p| std::cmp::Reverse(p.updated_at)),
            Sort::Name => files.sort_by_key(|p| p.name.to_lowercase()),
            Sort::Size => files.sort_by_key(|p| std::cmp::Reverse(u64::from(p.width) * u64::from(p.height))),
        }
        if self.home.reversed {
            files.reverse();
        }
        if files.is_empty() {
            let text = if self.projects_cache.is_empty() {
                "No files yet. Choose New file or Open to start."
            } else {
                "No file name matches the filter."
            };
            ui.label(RichText::new(text).weak());
            return;
        }

        let mut choice = None;
        if self.home.list_view {
            for p in &files {
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 44.0), Sense::click());
                let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                if resp.hovered() {
                    ui.painter().rect_filled(rect, 4.0, ui.visuals().faint_bg_color);
                }
                self.draw_preview(ui, &p.id, Rect::from_min_size(rect.min + Vec2::new(4.0, 4.0), Vec2::new(48.0, 36.0)));
                let info = format!("{} × {} px   {} layer(s)   {}", p.width, p.height, p.layer_count, ago(p.updated_at, Utc::now()));
                let (strong, weak) = (ui.visuals().strong_text_color(), ui.visuals().weak_text_color());
                ui.painter().text(rect.left_center() + Vec2::new(64.0, 0.0), Align2::LEFT_CENTER, &p.name, FontId::proportional(13.5), strong);
                ui.painter().text(rect.right_center() - Vec2::new(8.0, 0.0), Align2::RIGHT_CENTER, info, FontId::proportional(12.0), weak);
                if resp.clicked() {
                    choice = Some(Choice::Open(p.id.clone()));
                }
                resp.context_menu(|ui| tile_menu(ui, p, &mut choice));
            }
        } else {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(12.0, 14.0);
                for p in &files {
                    let (rect, resp) = ui.allocate_exact_size(TILE, Sense::click());
                    let resp = resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(format!("{} × {} px", p.width, p.height));
                    let picture = Rect::from_min_size(rect.min, Vec2::new(TILE.x, 134.0));
                    let v = ui.visuals().clone();
                    ui.painter().rect_filled(picture, 4.0, v.faint_bg_color.gamma_multiply(0.7));
                    if resp.hovered() {
                        ui.painter().rect_stroke(picture, 4.0, Stroke::new(2.0_f32, BLUE), egui::StrokeKind::Inside);
                    }
                    self.draw_preview(ui, &p.id, picture.shrink(10.0));
                    let clip = ui.painter().with_clip_rect(rect);
                    clip.text(Pos2::new(rect.left(), picture.bottom() + 14.0), Align2::LEFT_CENTER, &p.name, FontId::proportional(12.5), v.strong_text_color());
                    clip.text(Pos2::new(rect.left(), picture.bottom() + 32.0), Align2::LEFT_CENTER, ago(p.updated_at, Utc::now()), FontId::proportional(11.0), v.weak_text_color());
                    // Right-click, or the button that appears on hover.
                    let dots = Rect::from_min_size(picture.right_top() + Vec2::new(-30.0, 4.0), Vec2::new(26.0, 20.0));
                    if resp.contains_pointer() || ui.memory(|m| m.any_popup_open()) {
                        let mut corner = ui.new_child(egui::UiBuilder::new().max_rect(dots));
                        corner.menu_button("…", |ui| tile_menu(ui, p, &mut choice));
                    }
                    if resp.clicked() {
                        choice = Some(Choice::Open(p.id.clone()));
                    }
                    resp.context_menu(|ui| tile_menu(ui, p, &mut choice));
                }
            });
        }
        match choice {
            Some(Choice::Open(id)) => self.open_existing_project(&id, ctx),
            Some(Choice::Rename(id, name)) => self.dialog = Dialog::RenameProject { id, name },
            Some(Choice::Delete(id, name)) => self.dialog = Dialog::DeleteProject { id, name },
            None => {}
        }
    }

    fn draw_preview(&self, ui: &egui::Ui, id: &str, space: Rect) {
        let Some((_, Some(texture))) = self.home.previews.get(id) else {
            return;
        };
        let size = texture.size_vec2();
        let size = size * (space.width() / size.x).min(space.height() / size.y);
        let at = Rect::from_center_size(space.center(), size);
        draw_checkerboard(ui.painter(), at, 6.0, super::Turned::new(at.center(), 0.0));
        ui.painter().image(texture.id(), at, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
    }

    /// Renders at most one missing or outdated preview per frame, so the screen stays responsive.
    fn load_one_preview(&mut self, ctx: &egui::Context) {
        let Some(meta) = self
            .projects_cache
            .iter()
            .find(|p| self.home.previews.get(&p.id).is_none_or(|(at, _)| *at != p.updated_at))
        else {
            return;
        };
        let (id, at) = (meta.id.clone(), meta.updated_at);
        // A project that cannot be read keeps an empty tile; opening it reports the error.
        let texture = self.engine.projects.load_project(&id).ok().and_then(|(meta, layers)| {
            let pixels = composite_layers(meta.width, meta.height, &layers);
            let full = image::RgbaImage::from_raw(meta.width, meta.height, pixels)?;
            let scale = (260.0 / meta.width.max(meta.height) as f32).min(1.0);
            let side = |v: u32| ((v as f32 * scale) as u32).max(1);
            let small = image::imageops::thumbnail(&full, side(meta.width), side(meta.height));
            let size = [small.width() as usize, small.height() as usize];
            let picture = ColorImage::from_rgba_unmultiplied(size, small.as_raw());
            Some(ctx.load_texture(format!("preview-{id}"), picture, TextureOptions::LINEAR))
        });
        self.home.previews.insert(id, (at, texture));
        ctx.request_repaint();
    }
}
