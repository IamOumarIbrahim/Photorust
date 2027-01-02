//! File > Open Recent, Revert and Save a Copy.
use std::path::{Path, PathBuf};

use crate::canvas::{Layer, composite_layers};
use crate::engine::RustEngine;
use crate::error::{PhotoRustError, Result};

const RECENT: usize = 10;

impl RustEngine {
    fn recent_file(&self) -> PathBuf {
        self.config_store.path().with_file_name("recent.json")
    }

    /// Files opened or saved lately, newest first. Missing ones are left out.
    pub fn recent_files(&self) -> Vec<PathBuf> {
        let text = std::fs::read_to_string(self.recent_file()).unwrap_or_default();
        let saved: Vec<PathBuf> = serde_json::from_str(&text).unwrap_or_default();
        saved.into_iter().filter(|p| p.is_file()).collect()
    }

    /// Notes `path` as the active document's file on disk and lists it first.
    pub(crate) fn remember_file(&mut self, path: &Path) {
        let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        if let Some(active) = self.active.as_mut() {
            active.source = Some(path.clone());
        }
        let mut list = self.recent_files();
        list.retain(|p| *p != path);
        list.insert(0, path);
        list.truncate(RECENT);
        // The list is a convenience: failing to write it must not fail an open or save.
        if let Ok(text) = serde_json::to_string_pretty(&list) {
            let _ = std::fs::write(self.recent_file(), text);
        }
    }

    /// Goes back to the last saved version, or to the file as opened. Undoable.
    pub fn revert(&mut self) -> Result<()> {
        let active = self.active.as_ref().ok_or(PhotoRustError::NoActiveProject)?;
        let (width, height, layers, channels, guides) = if active.persisted {
            let (meta, stored) = self.projects.load_project(&active.meta.id)?;
            let guides = self.projects.read_guides(&meta.id)?;
            let (channels, layers): (Vec<Layer>, Vec<Layer>) = stored.into_iter().partition(|l| l.channel);
            (meta.width, meta.height, layers, channels, guides)
        } else {
            let path = active.source.clone().ok_or_else(|| PhotoRustError::Io(std::io::Error::other("There is no saved version to go back to")))?;
            // Read in a second engine so a failed read leaves this document as it is.
            let mut other = RustEngine::new(self.projects.clone(), self.config_store.clone());
            other.read_image(&path)?;
            let read = other.active.ok_or(PhotoRustError::NoActiveProject)?;
            (read.meta.width, read.meta.height, read.layers, Vec::new(), Vec::new())
        };
        self.push_undo_snapshot("Revert");
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        (active.meta.width, active.meta.height) = (width, height);
        active.active_layer = layers.len().saturating_sub(1);
        active.composite_cache = composite_layers(width, height, &layers);
        (active.layers, active.channels, active.guides) = (layers, channels, guides);
        active.selection = None;
        active.mark_dirty();
        Ok(())
    }

    /// Writes a copy and leaves the document's name, file and unsaved mark alone.
    pub fn save_copy(&mut self, path: &Path, quality: u8) -> Result<()> {
        self.export_with_quality(path, quality)
    }
}
