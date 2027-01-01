//! The New Document screen: preset tiles on the left, preset details on the right.
use eframe::egui::{self, Align2, Color32, CursorIcon, FontId, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2};

use super::{PhotoRustApp, Screen};

const BLUE: Color32 = Color32::from_rgb(51, 127, 233);
const GRID: Color32 = Color32::from_rgb(37, 37, 37);
const BAR: Color32 = Color32::from_rgb(48, 48, 48);
const SIDE: Color32 = Color32::from_rgb(50, 50, 50);

/// Dark fields with a thin outline, as on the reference screen.
fn field_style(ui: &mut egui::Ui) {
    let v = ui.visuals_mut();
    v.override_text_color = Some(Color32::from_gray(225));
    v.extreme_bg_color = GRID;
    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.weak_bg_fill = GRID;
        w.bg_fill = GRID;
        w.bg_stroke = Stroke::new(1.0_f32, Color32::from_gray(74));
        w.corner_radius = 4.into();
    }
    v.widgets.hovered.bg_stroke.color = Color32::from_gray(130);
    ui.spacing_mut().interact_size.y = 26.0;
    ui.spacing_mut().button_padding = Vec2::new(8.0, 4.0);
}

#[derive(Default, Clone, Copy, PartialEq)]
pub(super) enum Unit {
    #[default]
    Pixels,
    Inches,
    Centimetres,
}

impl Unit {
    const ALL: [(Unit, &'static str); 3] =
        [(Unit::Pixels, "Pixels"), (Unit::Inches, "Inches"), (Unit::Centimetres, "Centimeters")];

    /// Pixels in one of this unit at `ppi` pixels per inch.
    pub(super) fn pixels(self, ppi: f32) -> f32 {
        match self {
            Unit::Pixels => 1.0,
            Unit::Inches => ppi,
            Unit::Centimetres => ppi / 2.54,
        }
    }
}

pub(super) struct NewDoc {
    /// Where the floating window was dragged to.
    at: Option<egui::Pos2>,
    tab: usize,
    unit: Unit,
    ppi: f32,
}

impl Default for NewDoc {
    fn default() -> Self {
        Self { at: None, tab: 0, unit: Unit::Pixels, ppi: 72.0 }
    }
}

impl NewDoc {
    /// Pixels per inch for the next document.
    pub(super) fn resolution(&self) -> f32 {
        self.ppi.clamp(1.0, 2400.0)
    }
}

#[cfg(test)]
impl NewDoc {
    pub(super) fn set_ppi(&mut self, ppi: f32) {
        self.ppi = ppi;
    }
}

const TABS: [&str; 7] = ["Recent", "Photo", "Print", "Art & Illustration", "Web", "Mobile", "Film & Video"];

type Preset = (&'static str, u32, u32, f32);

fn presets(tab: usize) -> &'static [Preset] {
    match tab {
        1 => &[("4 x 6 in", 1800, 1200, 300.0), ("5 x 7 in", 2100, 1500, 300.0), ("8 x 10 in", 2400, 3000, 300.0)],
        2 => &[("A4", 2480, 3508, 300.0), ("A5", 1748, 2480, 300.0), ("Letter", 2550, 3300, 300.0)],
        3 => &[("Square art", 3000, 3000, 300.0), ("Poster 12 x 18 in", 3600, 5400, 300.0), ("Comic page", 1988, 3056, 300.0)],
        4 => &[("Web HD", 1920, 1080, 72.0), ("Web large", 1366, 768, 72.0), ("Social square", 1080, 1080, 72.0)],
        5 => &[("Phone", 1080, 1920, 72.0), ("Phone large", 1290, 2796, 72.0), ("Tablet", 2048, 2732, 72.0)],
        6 => &[("HD 720p", 1280, 720, 72.0), ("Full HD", 1920, 1080, 72.0), ("4K UHD", 3840, 2160, 72.0)],
        _ => &[("Default", 800, 600, 72.0), ("Square", 1080, 1080, 72.0), ("Full HD", 1920, 1080, 72.0)],
    }
}

/// A sheet of paper with a folded corner and crop marks, in the shape of the preset.
fn page_icon(p: &egui::Painter, c: Pos2, (w, h): (u32, u32)) {
    let k = 52.0 / w.max(h) as f32;
    let r = Rect::from_center_size(c, Vec2::new((w as f32 * k).max(24.0), (h as f32 * k).max(24.0)));
    let s = Stroke::new(1.5_f32, Color32::from_gray(215));
    let fold = 10.0;
    let corner = Pos2::new(r.right() - fold, r.top());
    let below = Pos2::new(r.right(), r.top() + fold);
    let path = [Pos2::new(r.left(), r.top() + 8.0), r.left_bottom(), r.right_bottom(), below, corner, Pos2::new(r.left() + 8.0, r.top())];
    for pair in path.windows(2) {
        p.line_segment([pair[0], pair[1]], s);
    }
    p.line_segment([corner, Pos2::new(corner.x, below.y)], s);
    p.line_segment([Pos2::new(corner.x, below.y), below], s);
    p.line_segment([Pos2::new(r.left() - 8.0, r.top()), Pos2::new(r.left() + 3.0, r.top())], s);
    p.line_segment([Pos2::new(r.left(), r.top() - 8.0), Pos2::new(r.left(), r.top() + 3.0)], s);
}

/// A small button showing a page of the given shape.
fn orientation(ui: &mut egui::Ui, page: Vec2, on: bool, name: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
    if on {
        ui.painter().rect_filled(rect, 3.0, BLUE);
    }
    ui.painter().rect_stroke(Rect::from_center_size(rect.center(), page), 1.0, Stroke::new(1.5_f32, Color32::WHITE), StrokeKind::Inside);
    resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(name).clicked()
}

impl PhotoRustApp {
    pub(super) fn render_canvas_picker(&mut self, ctx: &egui::Context) {
        let fill = |c: Color32| egui::Frame::new().fill(c).inner_margin(egui::Margin::same(16));
        // Home stays visible, and inert, behind the floating window.
        self.render_projects_screen(ctx);
        let screen = ctx.screen_rect();
        let size = Vec2::new(1280.0, 720.0).min(screen.size() - Vec2::splat(24.0));
        let mut create = false;
        let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        egui::Area::new(egui::Id::new("new_doc_shade")).order(egui::Order::Middle).fixed_pos(screen.min).show(ctx, |ui| {
            ui.allocate_response(screen.size(), Sense::click_and_drag());
            ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(120));
        });
        let window = egui::Window::new("New Document")
            .id(egui::Id::new("new_doc_window"))
            .title_bar(false)
            .frame(egui::Frame::new().fill(GRID).stroke(Stroke::new(1.0_f32, Color32::from_gray(90))))
            .order(egui::Order::Foreground)
            .current_pos(self.new_doc.at.unwrap_or(screen.center() - size * 0.5))
            .constrain(false)
            .resizable(false)
            .fixed_size(size);
        window.show(ctx, |ui| {
        ui.set_min_size(size);
        ui.set_max_size(size);
        ui.spacing_mut().item_spacing.y = 0.0;
        egui::TopBottomPanel::top("new_doc_title").frame(egui::Frame::new().fill(Color32::WHITE).inner_margin(egui::Margin::symmetric(6, 5))).show_inside(ui, |ui| {
            let bar = Rect::from_min_size(ui.max_rect().min, Vec2::new(ui.available_width() - 30.0, 18.0));
            let grip = ui.interact(bar, ui.id().with("title_grip"), Sense::drag());
            if grip.dragged() {
                let now = self.new_doc.at.unwrap_or(screen.center() - size * 0.5);
                // Part of the title bar always stays on screen.
                let keep = Rect::from_min_max(screen.min - Vec2::new(size.x - 80.0, 0.0), screen.max - Vec2::new(80.0, 30.0));
                self.new_doc.at = Some(keep.clamp(now + grip.drag_delta()));
            }
            ui.horizontal(|ui| {
                ui.add(egui::Label::new(RichText::new("New Document").size(13.0).color(Color32::BLACK)).selectable(false));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(24.0, 16.0), Sense::click());
                    let cross = Rect::from_center_size(rect.center(), Vec2::splat(10.0));
                    let stroke = Stroke::new(1.2_f32, Color32::BLACK);
                    ui.painter().line_segment([cross.left_top(), cross.right_bottom()], stroke);
                    ui.painter().line_segment([cross.right_top(), cross.left_bottom()], stroke);
                    if resp.on_hover_text("Close (Esc)").clicked() {
                        self.screen = self.after_new_doc();
                    }
                });
            });
        });
        egui::TopBottomPanel::top("new_doc_tabs").frame(fill(BAR)).show_inside(ui, |ui| {
            ui.visuals_mut().override_text_color = Some(Color32::from_gray(225));
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 22.0;
                for (i, name) in TABS.iter().enumerate() {
                    let on = self.new_doc.tab == i;
                    let text = RichText::new(*name).size(13.5);
                    let resp = ui.add(egui::Button::new(if on { text.strong() } else { text }).frame(false));
                    if on {
                        ui.painter().hline(resp.rect.x_range(), resp.rect.bottom() + 4.0, Stroke::new(2.0_f32, Color32::WHITE));
                    }
                    if resp.clicked() {
                        self.new_doc.tab = i;
                    }
                }
            });
        });
        egui::SidePanel::right("new_doc_details").frame(fill(SIDE)).exact_width(290.0).resizable(false).show_inside(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            field_style(ui);
            egui::TopBottomPanel::bottom("new_doc_buttons").frame(egui::Frame::new()).show_inside(ui, |ui| {
                if let Some(err) = &self.canvas_error {
                    ui.colored_label(Color32::from_rgb(255, 120, 120), err);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let round = |text: &str| egui::Button::new(RichText::new(text).strong().color(Color32::WHITE)).corner_radius(16).min_size(Vec2::new(70.0, 30.0));
                    close |= ui.add(round("Close").fill(Color32::TRANSPARENT).stroke(Stroke::new(1.5_f32, Color32::WHITE))).clicked();
                    create |= ui.add(round("Create").fill(BLUE)).clicked();
                });
            });
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| self.preset_details(ui));
        });
        egui::CentralPanel::default().frame(fill(GRID)).show_inside(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| self.preset_tiles(ui));
        });
        });
        if create {
            self.create_project_from_picker(ctx);
        } else if close {
            self.screen = self.after_new_doc();
        }
    }

    fn preset_tiles(&mut self, ui: &mut egui::Ui) {
        let mut list: Vec<(String, u32, u32, Option<f32>)> = Vec::new();
        if self.new_doc.tab == 0 {
            // Sizes of your own recent projects, newest first.
            for p in &self.projects_cache {
                if list.len() < 9 && !list.iter().any(|t| (t.1, t.2) == (p.width, p.height)) {
                    list.push(("Custom".into(), p.width, p.height, None));
                }
            }
        }
        for &(name, w, h, ppi) in presets(self.new_doc.tab) {
            if !list.iter().any(|t| (t.1, t.2) == (w, h)) {
                list.push((name.into(), w, h, Some(ppi)));
            }
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(10.0, 10.0);
            for (name, w, h, ppi) in list {
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(148.0, 140.0), Sense::click());
                let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                let on = (self.new_width, self.new_height) == (w, h);
                let p = ui.painter();
                if on || resp.hovered() {
                    p.rect_filled(rect, 3.0, Color32::from_gray(56));
                }
                if on {
                    p.rect_stroke(rect, 3.0, Stroke::new(2.0_f32, BLUE), StrokeKind::Inside);
                }
                page_icon(p, rect.center_top() + Vec2::new(0.0, 50.0), (w, h));
                p.text(rect.center_bottom() - Vec2::new(0.0, 38.0), Align2::CENTER_CENTER, name, FontId::proportional(12.5), Color32::WHITE);
                let mut size = format!("{w} x {h} px");
                if let Some(ppi) = ppi {
                    size += &format!(" @ {ppi} ppi");
                }
                p.text(rect.center_bottom() - Vec2::new(0.0, 20.0), Align2::CENTER_CENTER, size, FontId::proportional(11.0), Color32::from_gray(185));
                if resp.clicked() {
                    (self.new_width, self.new_height) = (w, h);
                    self.new_doc.ppi = ppi.unwrap_or(self.new_doc.ppi);
                }
            }
        });
    }

    fn preset_details(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new("PRESET DETAILS").size(11.0));
        ui.add(egui::TextEdit::singleline(&mut self.new_name).desired_width(f32::INFINITY).hint_text("Name"));
        ui.add_space(8.0);
        let (unit, ppi) = (self.new_doc.unit, self.new_doc.ppi);
        let per = unit.pixels(ppi);
        let size_field = |ui: &mut egui::Ui, px: &mut u32| {
            let mut value = *px as f32 / per;
            let decimals = if unit == Unit::Pixels { 0 } else { 2 };
            let drag = egui::DragValue::new(&mut value).range(1.0 / per..=8192.0 / per).speed(1.0 / per).max_decimals(decimals);
            if ui.add_sized([64.0, 26.0], drag).changed() {
                *px = ((value * per).round() as u32).clamp(1, 8192);
            }
        };
        ui.label("Width");
        ui.horizontal(|ui| {
            size_field(ui, &mut self.new_width);
            let current = Unit::ALL.iter().find(|u| u.0 == unit).map_or("", |u| u.1);
            egui::ComboBox::from_id_salt("new_doc_unit").width(130.0).selected_text(current).show_ui(ui, |ui| {
                for (u, label) in Unit::ALL {
                    ui.selectable_value(&mut self.new_doc.unit, u, label);
                }
            });
        });
        ui.label("Height");
        ui.horizontal(|ui| {
            size_field(ui, &mut self.new_height);
            let tall = self.new_height >= self.new_width;
            ui.label("Orientation");
            let portrait = orientation(ui, Vec2::new(9.0, 14.0), tall, "Portrait");
            let landscape = orientation(ui, Vec2::new(14.0, 9.0), !tall, "Landscape");
            if (portrait && !tall) || (landscape && self.new_width != self.new_height && tall) {
                std::mem::swap(&mut self.new_width, &mut self.new_height);
            }
        });
        ui.label("Resolution");
        ui.horizontal(|ui| {
            ui.add_sized([64.0, 26.0], egui::DragValue::new(&mut self.new_doc.ppi).range(1.0..=2400.0).max_decimals(0));
            ui.label("Pixels/Inch");
        });
        ui.add_space(8.0);
        ui.label("Color Mode");
        ui.add_enabled(false, egui::Button::new("RGB Color, 8 bit")).on_disabled_hover_text("Only RGB 8 bit is available");
        ui.label("Background Contents");
        ui.horizontal(|ui| {
            let now = match (self.new_bg_transparent, self.new_bg_rgb) {
                (true, _) => "Transparent",
                (_, [255, 255, 255]) => "White",
                (_, [0, 0, 0]) => "Black",
                _ => "Custom",
            };
            egui::ComboBox::from_id_salt("new_doc_bg").width(150.0).selected_text(now).show_ui(ui, |ui| {
                for (label, rgb) in [("White", Some([255; 3])), ("Black", Some([0; 3])), ("Transparent", None)] {
                    if ui.selectable_label(now == label, label).clicked() {
                        self.new_bg_transparent = rgb.is_none();
                        self.new_bg_rgb = rgb.unwrap_or(self.new_bg_rgb);
                    }
                }
            });
            if ui.color_edit_button_srgb(&mut self.new_bg_rgb).changed() {
                self.new_bg_transparent = false;
            }
        });
        ui.add_space(8.0);
        egui::CollapsingHeader::new("Advanced Options").default_open(true).show(ui, |ui| {
            ui.label("Color Profile");
            ui.add_enabled(false, egui::Button::new("Don't Color Manage"));
            ui.label("Pixel Aspect Ratio");
            ui.add_enabled(false, egui::Button::new("Square Pixels"));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::Unit;

    #[test]
    fn units_convert_to_pixels() {
        assert_eq!(Unit::Pixels.pixels(300.0), 1.0);
        assert_eq!(Unit::Inches.pixels(300.0), 300.0);
        assert_eq!(Unit::Centimetres.pixels(254.0), 100.0);
    }
}

impl PhotoRustApp {
    /// Closing New Document returns to the open document, if there is one.
    fn after_new_doc(&self) -> Screen {
        if self.engine.active.is_some() { Screen::Editor } else { Screen::Projects }
    }
}
