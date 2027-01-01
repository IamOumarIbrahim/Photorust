use std::fs;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use image::{ImageFormat, RgbaImage};
use serde::{Deserialize, Serialize};

use crate::canvas::Layer;
use crate::error::{PhotoRustError, Result};
use crate::style::LayerStyle;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectMeta {
    pub id: String,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub background: [u8; 4],
    pub layer_count: usize,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    /// Pixels per inch, used by Print Size.
    #[serde(default = "default_resolution")]
    pub resolution: f32,
}

/// Also what projects saved before resolution existed open with.
pub const DEFAULT_RESOLUTION: f32 = 72.0;

fn default_resolution() -> f32 {
    DEFAULT_RESOLUTION
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct LayerManifestEntry {
    id: String,
    name: String,
    visible: bool,
    #[serde(default)]
    locked: bool,
    #[serde(default)]
    background: bool,
    opacity: f32,
    file: String,
    #[serde(default)]
    x: i32,
    #[serde(default)]
    y: i32,
    #[serde(default)]
    style: LayerStyle,
    #[serde(default)]
    text: Option<Box<crate::text::TextData>>,
    #[serde(default)]
    mask: Option<Box<crate::mask::Mask>>,
    #[serde(default)]
    adjustment: Option<crate::filters::Filter>,
    #[serde(default)]
    group: bool,
    #[serde(default)]
    parent: Option<String>,
    #[serde(default)]
    clipped: bool,
    #[serde(default)]
    isolated: bool,
    #[serde(default)]
    channel: bool,
}

#[derive(Debug, Clone)]
pub struct ProjectsStore {
    root: PathBuf,
}

impl ProjectsStore {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn default_root() -> PathBuf {
        dirs::data_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("photorust")
    }

    pub fn default_store() -> Self {
        Self::new(Self::default_root())
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn index_path(&self) -> PathBuf {
        self.root.join("projects.json")
    }

    fn project_dir(&self, id: &str) -> PathBuf {
        self.root.join("data").join(id)
    }

    /// UML: PI::readProjectsList() — reads and returns all saved project metadata sorted by recent update.
    pub fn read_projects_list(&self) -> Result<Vec<ProjectMeta>> {
        let index = self.index_path();
        if !index.exists() {
            return Ok(Vec::new());
        }
        let raw = fs::read_to_string(index)?;
        let mut list: Vec<ProjectMeta> = serde_json::from_str(&raw)?;
        list.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        Ok(list)
    }

    pub fn project_exists(&self, id: &str) -> Result<bool> {
        let list = self.read_projects_list()?;
        Ok(list.iter().any(|p| p.id == id))
    }

    /// UML: PI::addProject() — persists a brand new project record and its layers.
    pub fn add_project(&self, meta: &ProjectMeta, layers: &[Layer]) -> Result<ProjectMeta> {
        let mut list = self.read_projects_list()?;
        let mut stored = meta.clone();
        stored.layer_count = layers.iter().filter(|l| !l.channel).count();
        stored.updated_at = Utc::now();
        self.write_project_layers(&stored.id, layers)?;
        list.retain(|p| p.id != stored.id);
        list.push(stored.clone());
        self.write_index(&list)?;
        Ok(stored)
    }

    /// UML: PI::updateState() — updates an existing project's metadata and layer buffers.
    pub fn update_state(&self, meta: &ProjectMeta, layers: &[Layer]) -> Result<ProjectMeta> {
        let mut list = self.read_projects_list()?;
        let pos = list
            .iter()
            .position(|p| p.id == meta.id)
            .ok_or_else(|| PhotoRustError::ProjectNotFound(meta.id.clone()))?;
        let mut updated = meta.clone();
        updated.layer_count = layers.iter().filter(|l| !l.channel).count();
        updated.updated_at = Utc::now();
        self.write_project_layers(&updated.id, layers)?;
        list[pos] = updated.clone();
        self.write_index(&list)?;
        Ok(updated)
    }

    pub fn load_project(&self, id: &str) -> Result<(ProjectMeta, Vec<Layer>)> {
        let list = self.read_projects_list()?;
        let meta = list
            .into_iter()
            .find(|p| p.id == id)
            .ok_or_else(|| PhotoRustError::ProjectNotFound(id.to_string()))?;

        let dir = self.project_dir(id);
        let manifest_path = dir.join("layers.json");
        if !manifest_path.exists() {
            let fallback = Layer::new_filled(
                "layer-0".into(),
                "Background".into(),
                meta.width,
                meta.height,
                meta.background,
            );
            return Ok((meta, vec![fallback]));
        }

        let raw = fs::read_to_string(manifest_path)?;
        let entries: Vec<LayerManifestEntry> = serde_json::from_str(&raw)?;
        let mut layers = Vec::with_capacity(entries.len());

        for entry in entries {
            let img_path = dir.join(&entry.file);
            let img = image::open(&img_path)?.to_rgba8();
            let empty = entry.group || entry.adjustment.is_some();
            let (width, height, pixels) =
                if empty { (0, 0, Vec::new()) } else { (img.width(), img.height(), img.into_raw()) };
            layers.push(Layer {
                id: entry.id,
                name: entry.name,
                visible: entry.visible,
                locked: entry.locked,
                background: entry.background,
                opacity: entry.opacity,
                width,
                height,
                x: entry.x,
                y: entry.y,
                pixels,
                style: entry.style,
                text: entry.text,
                mask: match entry.mask {
                    Some(mut mask) => {
                        mask.data = image::open(dir.join(format!("{}.mask.png", entry.file)))?.to_luma8().into_raw();
                        Some(mask)
                    }
                    None => None,
                },
                adjustment: entry.adjustment,
                group: entry.group,
                parent: entry.parent,
                clipped: entry.clipped,
                isolated: entry.isolated,
                channel: entry.channel,
            });
        }

        if layers.is_empty() {
            layers.push(Layer::new_filled(
                "layer-0".into(),
                "Background".into(),
                meta.width,
                meta.height,
                meta.background,
            ));
        }

        Ok((meta, layers))
    }

    pub fn write_guides(&self, id: &str, guides: &[crate::engine::Guide]) -> Result<()> {
        let path = self.project_dir(id).join("guides.json");
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, serde_json::to_string(guides)?)?;
        fs::rename(&tmp, path)?;
        Ok(())
    }

    /// Projects saved before guides existed have no file.
    pub fn read_guides(&self, id: &str) -> Result<Vec<crate::engine::Guide>> {
        let path = self.project_dir(id).join("guides.json");
        if !path.exists() {
            return Ok(Vec::new());
        }
        Ok(serde_json::from_str(&fs::read_to_string(path)?)?)
    }

    pub fn delete_project(&self, id: &str) -> Result<()> {
        let mut list = self.read_projects_list()?;
        let before = list.len();
        list.retain(|p| p.id != id);
        if list.len() == before {
            return Err(PhotoRustError::ProjectNotFound(id.to_string()));
        }
        self.write_index(&list)?;
        let dir = self.project_dir(id);
        if dir.exists() {
            fs::remove_dir_all(dir)?;
        }
        Ok(())
    }

    /// Projects in Deleted, most recently deleted last. Their files stay on disk.
    pub fn read_deleted_list(&self) -> Result<Vec<ProjectMeta>> {
        let path = self.root.join("deleted.json");
        if !path.exists() {
            return Ok(Vec::new());
        }
        Ok(serde_json::from_str(&fs::read_to_string(path)?)?)
    }

    fn write_deleted(&self, list: &[ProjectMeta]) -> Result<()> {
        fs::create_dir_all(&self.root)?;
        let path = self.root.join("deleted.json");
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, serde_json::to_string_pretty(list)?)?;
        fs::rename(&tmp, path)?;
        Ok(())
    }

    /// Moves a project to Deleted. It is listed there before it leaves the index, so a crash cannot lose it.
    pub fn trash_project(&self, id: &str) -> Result<()> {
        let mut list = self.read_projects_list()?;
        let pos = list.iter().position(|p| p.id == id).ok_or_else(|| PhotoRustError::ProjectNotFound(id.to_string()))?;
        let mut deleted = self.read_deleted_list()?;
        deleted.retain(|p| p.id != id);
        deleted.push(list.remove(pos));
        self.write_deleted(&deleted)?;
        self.write_index(&list)
    }

    pub fn restore_project(&self, id: &str) -> Result<()> {
        let mut deleted = self.read_deleted_list()?;
        let pos = deleted.iter().position(|p| p.id == id).ok_or_else(|| PhotoRustError::ProjectNotFound(id.to_string()))?;
        let mut list = self.read_projects_list()?;
        list.retain(|p| p.id != id);
        list.push(deleted.remove(pos));
        self.write_index(&list)?;
        self.write_deleted(&deleted)
    }

    /// Removes a project in Deleted for good.
    pub fn purge_project(&self, id: &str) -> Result<()> {
        let mut deleted = self.read_deleted_list()?;
        let before = deleted.len();
        deleted.retain(|p| p.id != id);
        if deleted.len() == before {
            return Err(PhotoRustError::ProjectNotFound(id.to_string()));
        }
        let dir = self.project_dir(id);
        if dir.exists() {
            fs::remove_dir_all(dir)?;
        }
        self.write_deleted(&deleted)
    }

    pub fn rename_project(&self, id: &str, new_name: &str) -> Result<ProjectMeta> {
        let mut list = self.read_projects_list()?;
        let item = list
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or_else(|| PhotoRustError::ProjectNotFound(id.to_string()))?;
        item.name = new_name.trim().to_string();
        item.updated_at = Utc::now();
        let cloned = item.clone();
        self.write_index(&list)?;
        Ok(cloned)
    }

    fn write_index(&self, list: &[ProjectMeta]) -> Result<()> {
        fs::create_dir_all(&self.root)?;
        let path = self.index_path();
        let tmp = path.with_extension("json.tmp");
        let serialized = serde_json::to_string_pretty(list)?;
        fs::write(&tmp, serialized)?;
        fs::rename(&tmp, path)?;
        Ok(())
    }

    fn write_project_layers(&self, id: &str, layers: &[Layer]) -> Result<()> {
        let target = self.project_dir(id);
        let dir = target.with_extension("tmp");
        if dir.exists() {
            fs::remove_dir_all(&dir)?;
        }
        fs::create_dir_all(&dir)?;

        let mut manifest = Vec::with_capacity(layers.len());
        for (idx, layer) in layers.iter().enumerate() {
            let file = format!("layer_{idx}.png");
            let img_path = dir.join(&file);
            if let Some(mask) = &layer.mask {
                image::GrayImage::from_raw(mask.width, mask.height, mask.data.clone())
                    .ok_or(PhotoRustError::InvalidCanvasSize { width: mask.width, height: mask.height })?
                    .save_with_format(dir.join(format!("{file}.mask.png")), ImageFormat::Png)?;
            }
            // PNG cannot be 0 x 0, so layers without pixels store one clear pixel.
            let (w, h, pixels) = if layer.is_empty_kind() { (1, 1, vec![0; 4]) } else { (layer.width, layer.height, layer.pixels.clone()) };
            let img = RgbaImage::from_raw(w, h, pixels)
                .ok_or_else(|| PhotoRustError::InvalidCanvasSize {
                    width: layer.width,
                    height: layer.height,
                })?;
            img.save_with_format(img_path, ImageFormat::Png)?;
            manifest.push(LayerManifestEntry {
                id: layer.id.clone(),
                name: layer.name.clone(),
                visible: layer.visible,
                locked: layer.locked,
                background: layer.background,
                opacity: layer.opacity,
                file,
                x: layer.x,
                y: layer.y,
                style: layer.style.clone(),
                text: layer.text.clone(),
                mask: layer.mask.clone(),
                adjustment: layer.adjustment,
                group: layer.group,
                parent: layer.parent.clone(),
                clipped: layer.clipped,
                isolated: layer.isolated,
                channel: layer.channel,
            });
        }

        let manifest_path = dir.join("layers.json");
        let serialized = serde_json::to_string_pretty(&manifest)?;
        fs::write(manifest_path, serialized)?;

        let old = target.with_extension("old");
        if old.exists() {
            fs::remove_dir_all(&old)?;
        }
        if target.exists() {
            fs::rename(&target, &old)?;
        }
        fs::rename(&dir, &target)?;
        if old.exists() {
            fs::remove_dir_all(old)?;
        }
        Ok(())
    }
}
