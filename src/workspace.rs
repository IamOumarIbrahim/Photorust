//! The dockable workspace: panels can be tabbed, split, resized, collapsed, floated and closed.

use eframe::egui::{self, Color32, Id, WidgetText};
use egui_dock::{DockArea, DockState, NodeIndex, Style, SurfaceIndex, TabViewer};
use serde::{Deserialize, Serialize};

use super::{AfterClose, Dialog, PhotoRustApp};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Panel {
    Canvas,
    Layers,
    Color,
    Swatches,
    Adjustments,
    Properties,
    Character,
    Paragraph,
    Channels,
    History,
}

impl Panel {
    /// The panels the Window menu lists; the canvas is always open.
    pub const TOOLS: [Panel; 9] = [
        Panel::Color,
        Panel::Swatches,
        Panel::Properties,
        Panel::Adjustments,
        Panel::Character,
        Panel::Paragraph,
        Panel::Layers,
        Panel::Channels,
        Panel::History,
    ];

    pub fn label(self) -> &'static str {
        ["Canvas", "Layers", "Color", "Swatches", "Adjustments", "Properties", "Character", "Paragraph", "Channels", "History"][self as usize]
    }
}

pub fn default_dock() -> DockState<Panel> {
    let mut dock = DockState::new(vec![Panel::Canvas]);
    let tree = dock.main_surface_mut();
    let [_, color] = tree.split_right(NodeIndex::root(), 0.76, vec![Panel::Color, Panel::Swatches]);
    let [_, properties] = tree.split_below(color, 0.16, vec![Panel::Properties, Panel::Adjustments]);
    let [_, character] = tree.split_below(properties, 0.28, vec![Panel::Character, Panel::Paragraph]);
    tree.split_below(character, 0.30, vec![Panel::Layers, Panel::Channels, Panel::History]);
    dock
}

/// The saved workspace, or the default one if there is none or it cannot be used.
pub fn load_dock(saved: &str) -> DockState<Panel> {
    #[derive(Deserialize)]
    struct Saved {
        dock: DockState<Panel>,
    }
    match toml::from_str::<Saved>(saved) {
        Ok(s) if s.dock.find_tab(&Panel::Canvas).is_some() => s.dock,
        _ => default_dock(),
    }
}

/// TOML, not JSON: the dock holds infinite rectangles, which JSON cannot store.
pub fn dock_to_string(dock: &DockState<Panel>) -> Option<String> {
    #[derive(Serialize)]
    struct Saved<'a> {
        dock: &'a DockState<Panel>,
    }
    toml::to_string(&Saved { dock }).ok()
}

struct Viewer<'a> {
    app: &'a mut PhotoRustApp,
}

impl TabViewer for Viewer<'_> {
    type Tab = Panel;

    fn title(&mut self, tab: &mut Panel) -> WidgetText {
        match (*tab, self.app.document_title()) {
            (Panel::Canvas, Some(title)) => title.into(),
            _ => tab.label().into(),
        }
    }

    // The canvas title changes while working, so the id must not come from the title.
    fn id(&mut self, tab: &mut Panel) -> Id {
        Id::new(("panel", tab.label()))
    }

    fn ui(&mut self, ui: &mut egui::Ui, tab: &mut Panel) {
        if self.app.editing_shape() && *tab != Panel::Canvas {
            ui.disable();
        }
        match tab {
            Panel::Canvas => {
                // The surround behind the picture is darker than the panels.
                let shade = if self.app.layout.dark_mode { 40 } else { 205 };
                ui.painter().rect_filled(ui.clip_rect(), 0.0, Color32::from_gray(shade));
                self.app.document_tabs(ui);
                let viewport = ui.available_rect_before_wrap();
                self.app.document_area(ui);
                self.app.action_bar(ui.ctx(), viewport);
            }
            Panel::Layers => self.app.render_layers_tab(ui),
            Panel::Color => self.app.render_color_panel(ui),
            Panel::Swatches => self.app.render_swatches_panel(ui),
            Panel::Adjustments => self.app.render_adjustments_tab(ui),
            Panel::Properties => self.app.render_properties_panel(ui),
            Panel::Character => self.app.render_character_panel(ui),
            Panel::Paragraph => self.app.render_paragraph_panel(ui),
            Panel::Channels => self.app.render_channels_panel(ui),
            Panel::History => self.app.render_history_panel(ui),
        }
    }

    fn on_close(&mut self, tab: &mut Panel) -> bool {
        if *tab == Panel::Canvas {
            self.app.dialog = Dialog::ConfirmCloseProject { then: AfterClose::Projects };
            return false;
        }
        true
    }

    fn allowed_in_windows(&self, tab: &mut Panel) -> bool {
        *tab != Panel::Canvas
    }

    fn scroll_bars(&self, tab: &Panel) -> [bool; 2] {
        // The canvas and the layer list scroll by themselves.
        match tab {
            Panel::Canvas | Panel::Layers => [false, false],
            _ => [false, true],
        }
    }
}

impl PhotoRustApp {
    pub(super) fn render_workspace(&mut self, ui: &mut egui::Ui) {
        let mut style = Style::from_egui(ui.style());
        style.overlay.overlay_type = egui_dock::OverlayType::HighlightedAreas;
        style.overlay.selection_color = Color32::from_rgba_unmultiplied(45, 140, 235, 140);
        style.tab.tab_body.inner_margin = egui::Margin::same(6);
        style.tab.tab_body.stroke = egui::Stroke::NONE;
        style.tab_bar.height = 32.0;
        style.tab_bar.corner_radius = egui::CornerRadius::ZERO;
        if self.layout.dark_mode {
            let gray = Color32::from_gray;
            style.tab_bar.bg_fill = gray(66);
            style.tab_bar.hline_color = gray(66);
            style.tab.tab_body.bg_fill = gray(83);
            style.separator.color_idle = gray(56);
            for tab in [&mut style.tab.active, &mut style.tab.focused, &mut style.tab.hovered] {
                tab.bg_fill = gray(83);
                tab.text_color = Color32::WHITE;
                tab.outline_color = gray(83);
                tab.corner_radius = egui::CornerRadius::ZERO;
            }
            style.tab.inactive.bg_fill = gray(66);
            style.tab.inactive.text_color = gray(170);
            style.tab.inactive.outline_color = gray(66);
        }
        if !self.layout.show_layers_panel || self.panels_hidden {
            self.render_canvas_viewport(ui);
            return;
        }
        let mut dock = std::mem::replace(&mut self.dock, DockState::new(Vec::new()));
        DockArea::new(&mut dock)
            .style(style)
            .show_leaf_close_all_buttons(false)
            .show_close_buttons(true)
            .show_inside(ui, &mut Viewer { app: self });
        self.dock = dock;
        // Save once the mouse is up, not for every pixel of a drag.
        if !ui.input(|i| i.pointer.any_down()) {
            self.remember_workspace();
        }
    }

    pub(super) fn remember_workspace(&mut self) {
        if let Some(now) = dock_to_string(&self.dock)
            && now != self.layout.workspace
        {
            self.layout.workspace = now;
            if let Err(e) = self.engine.config_store.save_layout_config(&self.layout) {
                self.set_status(format!("Could not save the workspace: {e}"), true);
            }
        }
    }

    /// Brings a panel to the front, opening it if it was closed.
    pub(super) fn show_panel(&mut self, panel: Panel) {
        self.layout.show_layers_panel = true;
        if let Some(at) = self.dock.find_tab(&panel) {
            self.dock.set_active_tab(at);
            return;
        }
        let beside = Panel::TOOLS.iter().find_map(|p| self.dock.find_tab(p));
        match beside {
            Some((surface, node, _)) => {
                self.dock.set_focused_node_and_surface((surface, node));
                self.dock.push_to_focused_leaf(panel);
            }
            None => {
                self.dock[SurfaceIndex::main()].split_right(NodeIndex::root(), 0.76, vec![panel]);
            }
        }
    }

    pub(super) fn reset_workspace(&mut self) {
        self.dock = default_dock();
        self.layout.show_layers_panel = true;
        self.layout.show_tools_panel = true;
        self.layout.show_options_bar = true;
        self.layout.tools_on_right = false;
        self.layout.show_action_bar = true;
        self.layout.action_bar_offset = [0.0, 0.0];
        self.save_layout();
    }

    pub(super) fn toggle_panel(&mut self, panel: Panel) {
        match self.dock.find_tab(&panel) {
            Some(at) => {
                self.dock.remove_tab(at);
            }
            None => self.show_panel(panel),
        }
    }

    pub(super) fn window_menu(&mut self, ui: &mut egui::Ui) {
        ui.menu_button("Window", |ui| {
            if ui.checkbox(&mut self.show_timelapse, "Timelapse").clicked() {
                ui.close_menu();
            }
            if ui.button("Actions").clicked() {
                self.show_actions = true;
                ui.close_menu();
            }
            ui.menu_button("Arrange", |ui| {
                if ui.button("Tile All Vertically").clicked() {
                    (self.tiled, self.tiled_rows, self.tiled_grid, self.tiled_stacked) = (true, false, false, false);
                    self.tile_textures.clear();
                    ui.close_menu();
                }
                if ui.button("Tile All Horizontally").clicked() {
                    (self.tiled, self.tiled_rows, self.tiled_grid, self.tiled_stacked) = (true, true, false, false);
                    self.tile_textures.clear();
                    ui.close_menu();
                }
                if ui.button("Tile All in a Grid").clicked() {
                    (self.tiled, self.tiled_rows, self.tiled_grid, self.tiled_stacked) = (true, false, true, false);
                    self.tile_textures.clear();
                    ui.close_menu();
                }
                if ui.button("3-up Stacked").clicked() {
                    (self.tiled, self.tiled_rows, self.tiled_grid, self.tiled_stacked) = (true, false, false, true);
                    self.tile_textures.clear();
                    ui.close_menu();
                }
                for (label, zoom, location) in [("Match Zoom", true, false), ("Match Location", false, true), ("Match Zoom and Location", true, true)] {
                    if ui.button(label).clicked() {
                        self.match_views(zoom, location);
                        ui.close_menu();
                    }
                }
                if ui.button("Consolidate All to Tabs").clicked() {
                    self.tiled = false;
                    ui.close_menu();
                }
            });
            for panel in Panel::TOOLS {
                let mut open = self.dock.find_tab(&panel).is_some();
                if ui.checkbox(&mut open, panel.label()).clicked() {
                    if open {
                        self.show_panel(panel);
                    } else if let Some(at) = self.dock.find_tab(&panel) {
                        self.dock.remove_tab(at);
                    }
                    ui.close_menu();
                }
            }
            let mut changed = ui.checkbox(&mut self.layout.show_tools_panel, "Tools").changed();
            changed |= ui.checkbox(&mut self.layout.show_options_bar, "Options Bar").changed();
            changed |= ui.checkbox(&mut self.layout.tools_on_right, "Tools on the Right").changed();
            changed |= ui.checkbox(&mut self.layout.show_action_bar, "Contextual Task Bar").changed();
            if changed {
                self.save_layout();
            }
            ui.separator();
            self.saved_workspace_items(ui);
            ui.separator();
            if ui.button("Reset Workspace").clicked() {
                self.reset_workspace();
                ui.close_menu();
            }
        });
    }

    fn saved_workspace_items(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.workspace_name).hint_text("Workspace name").desired_width(130.0));
            let ready = !self.workspace_name.trim().is_empty();
            if ui.add_enabled(ready, egui::Button::new("Save")).clicked() {
                self.save_workspace();
                ui.close_menu();
            }
        });
        let names: Vec<String> = self.layout.saved_workspaces.keys().cloned().collect();
        for name in names {
            ui.horizontal(|ui| {
                if ui.button(&name).clicked() {
                    self.apply_workspace(&name);
                    ui.close_menu();
                }
                if ui.small_button("Delete").clicked() {
                    self.layout.saved_workspaces.remove(&name);
                    self.save_layout();
                }
            });
        }
    }

    /// Saves the panel arrangement under the typed name, replacing one with the same name.
    pub(super) fn save_workspace(&mut self) {
        let name = self.workspace_name.trim().to_string();
        let Some(dock) = dock_to_string(&self.dock).filter(|_| !name.is_empty()) else {
            return;
        };
        let saved = crate::config::SavedWorkspace {
            dock,
            tools: self.layout.show_tools_panel,
            options_bar: self.layout.show_options_bar,
            tools_on_right: self.layout.tools_on_right,
        };
        self.layout.saved_workspaces.insert(name.clone(), saved);
        self.workspace_name.clear();
        self.save_layout();
        self.set_status(format!("Saved workspace \"{name}\""), false);
    }

    pub(super) fn apply_workspace(&mut self, name: &str) {
        let Some(saved) = self.layout.saved_workspaces.get(name).cloned() else {
            return;
        };
        self.dock = load_dock(&saved.dock);
        self.layout.show_layers_panel = true;
        self.layout.show_tools_panel = saved.tools;
        self.layout.show_options_bar = saved.options_bar;
        self.layout.tools_on_right = saved.tools_on_right;
        self.save_layout();
    }
}
