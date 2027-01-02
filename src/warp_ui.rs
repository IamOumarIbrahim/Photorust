//! Edit > Warp on the canvas: drag the mesh points, Enter applies, Esc cancels.
use eframe::egui::{self, Color32, Pos2, Rect, Shape, Stroke};

use super::{PhotoRustApp, ToolKind};
use crate::distort::{Quad, corners, distort, usable};
use crate::puppet;
use crate::warp::{Mesh, at, flat, warp};

/// Which of Edit > Transform's corner tools is open.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Corner {
    /// A corner slides along one side of the picture.
    Skew,
    /// A corner goes anywhere.
    Distort,
    /// Like Skew, with the other corner of that side mirroring it.
    Perspective,
    /// Transform Selection: a corner resizes the box; dragging inside moves it.
    Selection,
}

/// Corner index meaning the whole box is being dragged.
const WHOLE: usize = 4;

/// The corners after dragging corner `i` of `was` to `to`.
pub(crate) fn drag_corner(kind: Corner, was: &Quad, i: usize, to: (f32, f32)) -> Quad {
    let mut quad = *was;
    if kind == Corner::Selection {
        if i == WHOLE {
            // `to` is the distance dragged.
            return was.map(|p| (p.0 + to.0, p.1 + to.1));
        }
        // The opposite corner stays and the box stays straight.
        let fixed = was[(i + 2) % 4];
        let (x0, x1) = (fixed.0.min(to.0), fixed.0.max(to.0));
        let (y0, y1) = (fixed.1.min(to.1), fixed.1.max(to.1));
        return corners((x0, y0, x1.max(x0 + 1.0), y1.max(y0 + 1.0)));
    }
    let (dx, dy) = (to.0 - was[i].0, to.1 - was[i].1);
    let across = dx.abs() >= dy.abs();
    match kind {
        Corner::Distort | Corner::Selection => quad[i] = to,
        Corner::Skew if across => quad[i].0 = to.0,
        Corner::Skew => quad[i].1 = to.1,
        Corner::Perspective if across => {
            quad[i].0 = to.0;
            // The other end of the top or bottom side.
            quad[[1, 0, 3, 2][i]].0 -= dx;
        }
        Corner::Perspective => {
            quad[i].1 = to.1;
            quad[[3, 2, 1, 0][i]].1 -= dy;
        }
    }
    quad
}

pub(super) struct Warping {
    /// Set for Skew, Distort and Perspective: the corners now and when the drag began.
    quad: Option<(Corner, Quad, Quad)>,
    pub(super) mesh: Mesh,
    start: Mesh,
    from: (f32, f32, f32, f32),
    original: Box<crate::canvas::Layer>,
    grabbed: Option<usize>,
    /// Set for Puppet Warp, which has pins in place of the mesh.
    pub(super) pins: Option<Vec<puppet::Pin>>,
}

impl PhotoRustApp {
    pub(super) fn begin_warp(&mut self) {
        if self.warp.is_some() || self.transform.is_some() {
            return;
        }
        self.engine.commit_live_preview();
        let Some(layer) = self.engine.active.as_ref().and_then(|a| a.current_layer()) else { return };
        if layer.locked || layer.text.is_some() || layer.is_empty_kind() {
            self.set_status("Warp needs an unlocked pixel layer", true);
            return;
        }
        let (from, original) = (layer.content_bounds(), Box::new(layer.clone()));
        (self.view_angle, self.view_flip) = (0.0, false);
        self.warp = Some(Warping { mesh: flat(from), start: flat(from), from, original, grabbed: None, pins: None, quad: None });
        self.set_status("Warp: drag the points, Enter to apply, Esc to cancel", false);
    }

    pub(super) fn begin_puppet_warp(&mut self) {
        self.begin_warp();
        if let Some(w) = &mut self.warp {
            w.pins = Some(Vec::new());
            self.set_status("Puppet Warp: click to pin, drag a pin, Alt+click removes it, Enter applies", false);
        }
    }

    pub(super) fn begin_distort(&mut self, kind: Corner) {
        self.begin_warp();
        if let Some(w) = &mut self.warp {
            w.quad = Some((kind, corners(w.from), corners(w.from)));
            self.set_status("Drag a corner, Enter to apply, Esc to cancel", false);
        }
    }

    pub(super) fn begin_transform_selection(&mut self) {
        if self.warp.is_some() || self.transform.is_some() {
            return;
        }
        let Some(from) = self.engine.selection_bounds() else {
            self.set_status("Make a selection first", true);
            return;
        };
        (self.view_angle, self.view_flip) = (0.0, false);
        let original = Box::new(crate::canvas::Layer::new_transparent("selection".into(), "selection".into(), 1, 1));
        let quad = Some((Corner::Selection, corners(from), corners(from)));
        self.warp = Some(Warping { quad, mesh: flat(from), start: flat(from), from, original, grabbed: None, pins: None });
        self.set_status("Transform Selection: drag a corner or inside, Enter to apply, Esc to cancel", false);
    }

    /// Redraws the warped layer for the mesh as it now is.
    fn preview_warp(&mut self) {
        let (Some(w), Some(active)) = (&self.warp, self.engine.active.as_mut()) else { return };
        let (cw, ch) = (active.meta.width, active.meta.height);
        if let Some(layer) = active.layers.iter_mut().find(|l| l.id == w.original.id) {
            match &w.pins {
                _ if w.quad.is_some() => {
                    if let Some((_, quad, _)) = &w.quad {
                        distort(layer, &w.original, w.from, quad, cw, ch);
                    }
                }
                Some(pins) if pins.iter().any(|p| p.0 != p.1) => puppet::warp(layer, &w.original, pins, cw, ch),
                Some(_) => *layer = (*w.original).clone(),
                None => warp(layer, &w.original, w.from, &w.mesh, cw, ch),
            }
            active.mark_dirty();
            self.force_full_upload = true;
        }
    }

    pub(super) fn end_warp(&mut self, apply: bool) {
        let Some(w) = self.warp.take() else { return };
        if let Some((Corner::Selection, quad, _)) = w.quad {
            if apply && quad != corners(w.from) {
                let done = self.engine.transform_selection(&quad);
                self.report(done);
            }
            return;
        }
        let Some(active) = self.engine.active.as_mut() else { return };
        let Some(index) = active.layers.iter().position(|l| l.id == w.original.id) else { return };
        // The original goes back first, so the undo step holds the unwarped layer.
        active.layers[index] = *w.original;
        active.active_layer = index;
        active.mark_dirty();
        self.force_full_upload = true;
        let done = match &w.pins {
            _ if w.quad.is_some() => match w.quad {
                Some((_, quad, _)) if apply && quad != corners(w.from) => self.engine.distort_layer(&quad),
                _ => Ok(()),
            },
            Some(pins) if apply && pins.iter().any(|p| p.0 != p.1) => self.engine.puppet_warp(pins),
            None if apply && w.mesh != w.start => self.engine.warp_layer(&w.mesh),
            _ => Ok(()),
        };
        if let Err(e) = done {
            self.set_status(e.to_string(), true);
        }
    }

    /// Draws the mesh and moves its points. While this returns `true` the tools are off.
    pub(super) fn show_warp(&mut self, response: &egui::Response, painter: &egui::Painter, canvas: Rect, panning: bool) -> bool {
        let zoom = self.zoom;
        let hand = panning || self.tool == ToolKind::Hand;
        let Some(w) = &mut self.warp else { return false };
        let screen = |p: [f32; 2]| canvas.min + egui::vec2(p[0], p[1]) * zoom;
        let colour = Color32::from_rgb(56, 189, 248);
        if let Some((kind, quad, was)) = &mut w.quad {
            let at = |q: &Quad, i: usize| screen([q[i].0, q[i].1]);
            if !hand
                && response.drag_started_by(egui::PointerButton::Primary)
                && let Some(p) = response.ctx.input(|i| i.pointer.press_origin())
            {
                w.grabbed = (0..4).find(|&i| at(quad, i).distance(p) <= 14.0);
                let inside = Rect::from_two_pos(at(quad, 0), at(quad, 2)).contains(p);
                if w.grabbed.is_none() && *kind == Corner::Selection && inside {
                    w.grabbed = Some(WHOLE);
                }
                *was = *quad;
            }
            let mut moved = false;
            if let (Some(i), Some(p)) = (w.grabbed, response.interact_pointer_pos()) {
                let to = (p - canvas.min) / zoom;
                let to = match (i, response.ctx.input(|i| i.pointer.press_origin())) {
                    (WHOLE, Some(start)) => (p - start) / zoom,
                    _ => to,
                };
                let next = drag_corner(*kind, was, i, (to.x, to.y));
                // Corners that would cross are not taken.
                if usable(&next) && next != *quad {
                    *quad = next;
                    moved = true;
                }
            }
            if response.drag_stopped() {
                w.grabbed = None;
            }
            let points: Vec<Pos2> = (0..4).map(|i| at(quad, i)).collect();
            painter.add(Shape::closed_line(points.clone(), Stroke::new(1.0_f32, colour)));
            for p in points {
                painter.circle(p, 5.0, Color32::WHITE, Stroke::new(1.5_f32, colour));
            }
            if moved {
                self.preview_warp();
            }
            return true;
        }
        if let Some(pins) = &mut w.pins {
            let near = |pins: &[puppet::Pin], p: Pos2| (0..pins.len()).filter(|&i| screen(pins[i].1).distance(p) <= 10.0).min_by(|&a, &b| screen(pins[a].1).distance(p).total_cmp(&screen(pins[b].1).distance(p)));
            let mut moved = false;
            let pressed = response.ctx.input(|i| i.pointer.press_origin());
            if !hand && (response.clicked() || response.drag_started_by(egui::PointerButton::Primary)) && let Some(p) = pressed.or(response.interact_pointer_pos()) {
                let alt = response.ctx.input(|i| i.modifiers.alt);
                match near(pins, p) {
                    Some(i) if alt => {
                        pins.remove(i);
                        moved = true;
                        w.grabbed = None;
                    }
                    Some(i) => w.grabbed = Some(i),
                    None if !alt => {
                        let to = (p - canvas.min) / zoom;
                        // The point of the unbent picture that is under the pointer.
                        let from = puppet::map(&puppet::reversed(pins), [to.x, to.y]);
                        pins.push((from, [to.x, to.y]));
                        w.grabbed = Some(pins.len() - 1);
                    }
                    None => {}
                }
            }
            if response.dragged_by(egui::PointerButton::Primary)
                && let (Some(i), Some(p)) = (w.grabbed, response.interact_pointer_pos())
                && let Some(pin) = pins.get_mut(i)
            {
                let to = (p - canvas.min) / zoom;
                moved |= pin.1 != [to.x, to.y];
                pin.1 = [to.x, to.y];
            }
            if response.drag_stopped() || response.clicked() {
                w.grabbed = None;
            }
            for &(_, at) in pins.iter() {
                painter.circle(screen(at), 5.0, Color32::YELLOW, Stroke::new(1.5_f32, Color32::BLACK));
            }
            if moved {
                self.preview_warp();
            }
            return true;
        }
        if !hand
            && response.drag_started_by(egui::PointerButton::Primary)
            && let Some(p) = response.ctx.input(|i| i.pointer.press_origin())
        {
            w.grabbed = (0..16)
                .min_by(|&a, &b| screen(w.mesh[a]).distance(p).total_cmp(&screen(w.mesh[b]).distance(p)))
                .filter(|&i| screen(w.mesh[i]).distance(p) <= 14.0);
        }
        let mut moved = false;
        if let (Some(i), Some(p)) = (w.grabbed, response.interact_pointer_pos()) {
            let to = (p - canvas.min) / zoom;
            moved = w.mesh[i] != [to.x, to.y];
            w.mesh[i] = [to.x, to.y];
        }
        if response.drag_stopped() {
            w.grabbed = None;
        }
        for line in 0..4 {
            let t = line as f32 / 3.0;
            let curve = |across: bool| -> Vec<Pos2> {
                (0..=24)
                    .map(|k| {
                        let s = k as f32 / 24.0;
                        screen(if across { at(&w.mesh, s, t) } else { at(&w.mesh, t, s) })
                    })
                    .collect()
            };
            painter.add(Shape::line(curve(true), Stroke::new(1.0_f32, colour)));
            painter.add(Shape::line(curve(false), Stroke::new(1.0_f32, colour)));
        }
        for point in w.mesh {
            painter.circle(screen(point), 5.0, Color32::WHITE, Stroke::new(1.5_f32, colour));
        }
        if moved {
            self.preview_warp();
        }
        true
    }
}
