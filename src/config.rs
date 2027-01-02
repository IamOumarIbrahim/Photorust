use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::Result;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub engine: EngineConfig,
    pub layout: LayoutConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            engine: EngineConfig::default(),
            layout: LayoutConfig::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct EngineConfig {
    pub max_undo_steps: usize,
    pub default_width: u32,
    pub default_height: u32,
    pub default_background: [u8; 4],
    pub default_brush_size: f32,
    pub default_brush_color: [u8; 4],
    pub default_export_format: String,
    pub auto_save_interval_secs: u64,
    /// Extensions left out of the Export As list.
    pub hidden_export_formats: Vec<String>,
    /// Start the export dialog where the last export went.
    pub export_to_last_folder: bool,
    pub last_export_folder: String,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            max_undo_steps: 50,
            default_width: 1280,
            default_height: 720,
            default_background: [255, 255, 255, 255],
            default_brush_size: 8.0,
            default_brush_color: [0, 0, 0, 255],
            default_export_format: "png".to_string(),
            auto_save_interval_secs: 0,
            hidden_export_formats: Vec::new(),
            export_to_last_folder: false,
            last_export_folder: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LayoutConfig {
    pub show_tools_panel: bool,
    pub show_layers_panel: bool,
    pub show_grid: bool,
    pub show_rulers: bool,
    pub show_status_bar: bool,
    pub tools_panel_width: f32,
    pub layers_panel_width: f32,
    pub dark_mode: bool,
    /// Snap moved and resized layers to the canvas edges and center.
    pub snap: bool,
    pub default_zoom: f32,
    /// Where the panels are docked; empty means the default workspace.
    pub workspace: String,
    pub show_options_bar: bool,
    pub tools_on_right: bool,
    /// The floating bar of common actions, and where it was dragged from its usual place.
    pub show_action_bar: bool,
    pub action_bar_pinned: bool,
    pub action_bar_offset: [f32; 2],
    /// Layer thumbnail width in points (0: none), and whether it shows only the layer.
    pub thumbnail_size: u32,
    pub thumbnail_layer_bounds: bool,
    /// Version of the default panel set the saved workspace started from.
    pub dock_version: u32,
    /// Workspaces saved by name. Keep last: TOML writes tables after plain values.
    pub saved_workspaces: std::collections::BTreeMap<String, SavedWorkspace>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedWorkspace {
    pub dock: String,
    pub tools: bool,
    pub options_bar: bool,
    pub tools_on_right: bool,
}

impl Default for LayoutConfig {
    fn default() -> Self {
        Self {
            show_tools_panel: true,
            show_layers_panel: true,
            show_grid: false,
            thumbnail_size: 36,
            thumbnail_layer_bounds: false,
            show_rulers: false,
            show_status_bar: true,
            tools_panel_width: 210.0,
            layers_panel_width: 270.0,
            dark_mode: true,
            snap: true,
            default_zoom: 1.0,
            workspace: String::new(),
            show_options_bar: true,
            tools_on_right: false,
            show_action_bar: true,
            action_bar_pinned: false,
            action_bar_offset: [0.0, 0.0],
            dock_version: 0,
            saved_workspaces: Default::default(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ConfigStore {
    path: PathBuf,
}

impl ConfigStore {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn default_path() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("photorust")
            .join("config.toml")
    }

    pub fn default_store() -> Self {
        Self::new(Self::default_path())
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Reads the full application config (creating defaults on disk if missing).
    pub fn read_all(&self) -> Result<AppConfig> {
        if !self.path.exists() {
            let cfg = AppConfig::default();
            self.write_all(&cfg)?;
            return Ok(cfg);
        }
        let raw = fs::read_to_string(&self.path)?;
        let cfg: AppConfig = toml::from_str(&raw)?;
        Ok(cfg)
    }

    /// UML: Config::readConfig() — returns engine configuration data.
    pub fn read_config(&self) -> Result<EngineConfig> {
        Ok(self.read_all()?.engine)
    }

    /// UML: Config::readLayoutConfig() — returns saved GUI layout configuration.
    pub fn read_layout_config(&self) -> Result<LayoutConfig> {
        Ok(self.read_all()?.layout)
    }

    pub fn write_all(&self, cfg: &AppConfig) -> Result<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let serialized = toml::to_string_pretty(cfg)?;
        let tmp = self.path.with_extension("toml.tmp");
        fs::write(&tmp, serialized)?;
        fs::rename(&tmp, &self.path)?;
        Ok(())
    }

    pub fn save_layout_config(&self, layout: &LayoutConfig) -> Result<()> {
        let mut cfg = self.read_all().unwrap_or_default();
        cfg.layout = layout.clone();
        self.write_all(&cfg)
    }

    pub fn save_engine_config(&self, engine: &EngineConfig) -> Result<()> {
        let mut cfg = self.read_all().unwrap_or_default();
        cfg.engine = engine.clone();
        self.write_all(&cfg)
    }
}
