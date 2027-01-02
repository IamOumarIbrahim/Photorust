//! Layer masks, adjustment layers and groups.

use super::*;
use crate::filters::Filter;
use crate::mask::Mask;

impl ActiveProject {
    /// Where a new layer goes, and the group it joins.
    pub(super) fn insertion_point(&self) -> (usize, Option<String>) {
        match self.current_layer() {
            // On a header, the new layer goes to the top of that group.
            Some(l) if l.group => (self.active_layer, Some(l.id.clone())),
            Some(l) => ((self.active_layer + 1).min(self.layers.len()), l.parent.clone()),
            None => (self.layers.len(), None),
        }
    }

    /// Layers that travel with the one at `idx`: itself, plus its members for a header.
    pub(super) fn block_len(&self, idx: usize) -> usize {
        match self.layers.get(idx) {
            Some(l) if l.group => 1 + self.layers[..idx].iter().rev().take_while(|m| m.parent.as_deref() == Some(l.id.as_str())).count(),
            _ => 1,
        }
    }

    /// Moves a layer (or a whole group) so that it ends up at `to`.
    pub(super) fn move_block(&mut self, from: usize, to: usize) {
        let len = self.block_len(from);
        let start = from + 1 - len;
        let block: Vec<Layer> = self.layers.drain(start..=from).collect();
        let is_group = block.last().is_some_and(|l| l.group);
        // `at` is where the block starts among the remaining layers.
        let mut at = (to + 1).saturating_sub(len).min(self.layers.len());
        let joins = |layers: &[Layer], at: usize| layers.get(at).and_then(|above| if above.group { Some(above.id.clone()) } else { above.parent.clone() });
        if is_group {
            // Groups do not nest: skip past another group's members.
            while joins(&self.layers, at).is_some() {
                at = if to > from { at + 1 } else { at.saturating_sub(1) };
                if at == 0 {
                    break;
                }
            }
        }
        let parent = joins(&self.layers, at);
        self.layers.splice(at..at, block);
        let top = at + len - 1;
        if !is_group {
            self.layers[top].parent = parent;
        }
        self.active_layer = top;
    }
}

impl RustEngine {
    fn edit_layer(&mut self, name: &'static str, edit: impl FnOnce(&mut ActiveProject) -> Result<()>) -> Result<()> {
        self.commit_live_preview();
        self.push_undo_snapshot(name);
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        let done = edit(active);
        if done.is_ok() {
            active.mark_dirty();
        } else {
            self.discard_undo_step();
        }
        done
    }

    /// Adds a mask to the active layer. A selection becomes what stays visible.
    pub fn add_mask(&mut self) -> Result<()> {
        self.edit_layer("Add Layer Mask", |a| {
            let (w, h) = (a.meta.width, a.meta.height);
            let selection = a.selection.take();
            let layer = a.layers.get_mut(a.active_layer).ok_or(PhotoRustError::NoActiveProject)?;
            if layer.mask.is_some() {
                return Ok(());
            }
            let mut mask = Mask::filled(w, h, 255);
            if let Some(selection) = selection {
                for (i, v) in mask.data.iter_mut().enumerate() {
                    *v = selection.coverage((i % w as usize) as i32, (i / w as usize) as i32);
                }
                mask.outside = 0;
            }
            // A masked layer is no longer a Background.
            (layer.background, layer.locked) = (false, layer.locked && !layer.background);
            layer.mask = Some(Box::new(mask));
            Ok(())
        })
    }

    pub fn delete_mask(&mut self) -> Result<()> {
        self.edit_layer("Delete Layer Mask", |a| {
            a.current_layer_mut().ok_or(PhotoRustError::NoActiveProject)?.mask = None;
            Ok(())
        })
    }

    pub fn invert_mask(&mut self) -> Result<()> {
        self.edit_layer("Invert Mask", |a| {
            let mask = a.current_layer_mut().and_then(|l| l.mask.as_mut());
            mask.ok_or(PhotoRustError::NoPixels)?.invert();
            Ok(())
        })
    }

    pub fn toggle_mask(&mut self) -> Result<()> {
        self.edit_layer("Enable/Disable Mask", |a| {
            let mask = a.current_layer_mut().and_then(|l| l.mask.as_mut());
            let mask = mask.ok_or(PhotoRustError::NoPixels)?;
            mask.disabled = !mask.disabled;
            Ok(())
        })
    }

    /// Adds an adjustment layer above the active one, with a mask from the selection.
    pub(crate) fn add_adjustment_layer_now(&mut self, filter: Filter) -> Result<()> {
        self.add_layer(Some(filter.label().to_string()))?;
        let active = self.active.as_mut().ok_or(PhotoRustError::NoActiveProject)?;
        let (w, h) = (active.meta.width, active.meta.height);
        let mut mask = Mask::filled(w, h, 255);
        if let Some(selection) = active.selection.take() {
            for (i, v) in mask.data.iter_mut().enumerate() {
                *v = selection.coverage((i % w as usize) as i32, (i / w as usize) as i32);
            }
            mask.outside = 0;
        }
        let layer = active.current_layer_mut().ok_or(PhotoRustError::NoActiveProject)?;
        (layer.width, layer.height, layer.pixels) = (0, 0, Vec::new());
        layer.adjustment = Some(filter);
        layer.mask = Some(Box::new(mask));
        active.mark_dirty();
        Ok(())
    }

    /// Moves the active layer's content to `x`, `y` and scales it to `w` by `h`.
    /// A type layer only moves.
    pub fn set_layer_box(&mut self, x: i32, y: i32, w: u32, h: u32) -> Result<()> {
        let active = self.active.as_ref().ok_or(PhotoRustError::NoActiveProject)?;
        let (cw, ch) = (active.meta.width, active.meta.height);
        let layer = active.current_layer().ok_or(PhotoRustError::NoActiveProject)?;
        if layer.locked {
            return Err(PhotoRustError::LayerLocked);
        }
        let (x0, y0, x1, y1) = layer.content_bounds();
        if layer.is_empty_kind() || x1 <= x0 || y1 <= y0 {
            return Err(PhotoRustError::NoPixels);
        }
        let (old_w, old_h) = ((x1 - x0) as u32, (y1 - y0) as u32);
        let (w, h) = if layer.text.is_some() { (old_w, old_h) } else { (w.clamp(1, 30_000), h.clamp(1, 30_000)) };
        self.edit_layer("Transform", |a| {
            let layer = a.current_layer_mut().ok_or(PhotoRustError::NoActiveProject)?;
            if (w, h) != (old_w, old_h) {
                layer.reframe(x0 as i32, y0 as i32, x1 as i32, y1 as i32);
                let picture = image::RgbaImage::from_raw(old_w, old_h, std::mem::take(&mut layer.pixels)).ok_or(PhotoRustError::NoPixels)?;
                layer.pixels = image::imageops::resize(&picture, w, h, image::imageops::FilterType::Triangle).into_raw();
                (layer.width, layer.height) = (w, h);
            }
            let (bx, by, ..) = layer.content_bounds();
            layer.translate(x - bx as i32, y - by as i32, cw, ch);
            Ok(())
        })
    }

    /// Makes or releases the active layer's clipping mask.
    pub fn toggle_clipping(&mut self) -> Result<()> {
        let active = self.active.as_ref().ok_or(PhotoRustError::NoActiveProject)?;
        let layer = active.current_layer().ok_or(PhotoRustError::NoActiveProject)?;
        // There must be a layer below in the same group to clip to.
        let below = active.layers[..active.active_layer].iter().any(|l| l.parent == layer.parent);
        if layer.group || (!layer.clipped && !below) {
            return Err(PhotoRustError::NoPixels);
        }
        self.edit_layer("Clipping Mask", |a| {
            if let Some(layer) = a.current_layer_mut() {
                layer.clipped = !layer.clipped;
            }
            Ok(())
        })
    }

    /// Puts the active layer into a new group (Ctrl+G).
    pub fn group_active_layer(&mut self) -> Result<()> {
        self.edit_layer("Group Layers", |a| {
            let idx = a.active_layer;
            let layer = a.layers.get(idx).ok_or(PhotoRustError::NoActiveProject)?;
            if layer.group || layer.parent.is_some() {
                return Err(PhotoRustError::NestedGroup);
            }
            if layer.background && layer.locked {
                return Err(PhotoRustError::LayerLocked);
            }
            let id = a.next_layer_id();
            let number = 1 + a.layers.iter().filter(|l| l.group).count();
            let mut header = Layer::new_transparent(id.clone(), format!("Group {number}"), 0, 0);
            header.group = true;
            a.layers[idx].parent = Some(id);
            a.layers.insert(idx + 1, header);
            a.active_layer = idx + 1;
            Ok(())
        })
    }

    /// Dissolves the group of the active layer, keeping its members (Ctrl+Shift+G).
    pub fn ungroup(&mut self) -> Result<()> {
        self.edit_layer("Ungroup Layers", |a| {
            let layer = a.current_layer().ok_or(PhotoRustError::NoActiveProject)?;
            let id = if layer.group { Some(layer.id.clone()) } else { layer.parent.clone() };
            let id = id.ok_or(PhotoRustError::NestedGroup)?;
            a.layers.retain(|l| !(l.group && l.id == id));
            for l in &mut a.layers {
                if l.parent.as_deref() == Some(id.as_str()) {
                    l.parent = None;
                }
            }
            a.active_layer = a.active_layer.min(a.layers.len() - 1);
            Ok(())
        })
    }
}
