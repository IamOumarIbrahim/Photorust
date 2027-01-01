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
}

impl Panel {
    /// The panels the Window menu lists; the canvas is always open.
    pub const TOOLS: [Panel; 4] = [Panel::Color, Panel::Swatches, Panel::Adjustments, Panel::Layers];

    pub fn label(self) -> &'static str {
        ["Canvas", "Layers", "Color", "Swatches", "Adjustments"][self as usize]
    }
}

pub fn default_dock() -> DockState<Panel> {
    let mut dock = DockState::new(vec![Panel::Canvas]);
    let tree = dock.main_surface_mut();
    let [_, layers] = tree.split_right(NodeIndex::root(), 0.76, vec![Panel::Layers]);
    let [_, color] = tree.split_above(layers, 0.5, vec![Panel::Color, Panel::Swatches]);
    tree.split_below(color, 0.4, vec![Panel::Adjustments]);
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
        match (*tab, &self.app.engine.active) {
            (Panel::Canvas, Some(a)) => {
                let mark = if a.dirty { " *" } else { "" };
                format!("{} @ {:.1}% (RGBA/8){mark}", a.meta.name, self.app.zoom * 100.0).into()
            }
            _ => tab.label().into(),
        }
    }

    // The canvas title changes while working, so the id must not come from the title.
    fn id(&mut self, tab: &mut Panel) -> Id {
        Id::new(("panel", tab.label()))
    }

    fn ui(&mut self, ui: &mut egui::Ui, tab: &mut Panel) {
        if self.app.transform.is_some() && *tab != Panel::Canvas {
            ui.disable();
        }
        match tab {
            Panel::Canvas => self.app.render_canvas_viewport(ui),
            Panel::Layers => self.app.render_layers_tab(ui),
            Panel::Color => self.app.render_color_panel(ui),
            Panel::Swatches => self.app.render_swatches_panel(ui),
            Panel::Adjustments => self.app.render_adjustments_tab(ui),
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
        if !self.layout.show_layers_panel {
            self.render_canvas_viewport(ui);
            return;
        }
        let mut dock = std::mem::replace(&mut self.dock, DockState::new(Vec::new()));
        DockArea::new(&mut dock)
            .style(style)
            .show_leaf_close_all_buttons(false)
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

    pub(super) fn window_menu(&mut self, ui: &mut egui::Ui) {
        ui.menu_button("Window", |ui| {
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
            ui.separator();
            if ui.button("Reset Workspace").clicked() {
                self.dock = default_dock();
                self.layout.show_layers_panel = true;
                ui.close_menu();
            }
        });
    }
}
