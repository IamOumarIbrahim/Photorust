//! Edit > Keyboard Shortcuts. A changed shortcut is translated back to the
//! built-in one before anything reads the keyboard.
use std::collections::BTreeMap;

use eframe::egui::{self, Event, Key, Modifiers};

use super::PhotoRustApp;

/// Name and built-in shortcut of everything that can be moved.
pub(super) const COMMANDS: [(&str, &str); 28] = [
    ("Move Tool", "V"), ("Marquee Tool", "M"), ("Lasso Tool", "L"), ("Magic Wand Tool", "W"), ("Crop Tool", "C"),
    ("Eyedropper Tool", "I"), ("Remove Tool", "J"), ("Brush Tool", "B"), ("Clone Stamp Tool", "S"), ("Eraser Tool", "E"),
    ("Gradient Tool", "G"), ("Dodge Tool", "O"), ("Pen Tool", "P"), ("Type Tool", "T"), ("Shape Tool", "U"),
    ("Hand Tool", "H"), ("Rotate View Tool", "R"), ("Zoom Tool", "Z"), ("Swap Colors", "X"), ("Default Colors", "D"),
    ("Undo", "Ctrl+Z"), ("Redo", "Ctrl+Y"), ("Duplicate Layer", "Ctrl+J"), ("Free Transform", "Ctrl+T"),
    ("New Layer", "Ctrl+Shift+N"), ("Merge Down", "Ctrl+E"), ("Group Layers", "Ctrl+G"), ("Search", "Ctrl+F"),
];

#[derive(Default)]
pub(super) struct Keymap {
    /// Command name to the shortcut chosen for it.
    pub(super) changed: BTreeMap<String, String>,
    pub(super) open: bool,
    /// The command waiting for its new shortcut to be pressed.
    pub(super) waiting: Option<usize>,
}

fn name(key: Key, m: Modifiers) -> String {
    let ctrl = if m.ctrl || m.command { "Ctrl+" } else { "" };
    format!("{ctrl}{}{}{}", if m.alt { "Alt+" } else { "" }, if m.shift { "Shift+" } else { "" }, key.name())
}

fn parse(shortcut: &str) -> Option<(Key, Modifiers)> {
    let mut m = Modifiers::NONE;
    let mut parts: Vec<&str> = shortcut.split('+').collect();
    let key = Key::from_name(parts.pop()?)?;
    for part in parts {
        match part {
            "Ctrl" => (m.ctrl, m.command) = (true, true),
            "Alt" => m.alt = true,
            "Shift" => m.shift = true,
            _ => return None,
        }
    }
    Some((key, m))
}

impl Keymap {
    pub(super) fn shortcut(&self, index: usize) -> &str {
        let (command, built_in) = COMMANDS[index];
        self.changed.get(command).map_or(built_in, String::as_str)
    }

    /// Refuses a shortcut that another command already has.
    pub(super) fn assign(&mut self, index: usize, shortcut: &str) -> Result<(), String> {
        if let Some(other) = (0..COMMANDS.len()).find(|&i| i != index && self.shortcut(i) == shortcut) {
            return Err(format!("{shortcut} is already used by {}", COMMANDS[other].0));
        }
        let (command, built_in) = COMMANDS[index];
        if shortcut == built_in {
            self.changed.remove(command);
        } else {
            self.changed.insert(command.to_string(), shortcut.to_string());
        }
        Ok(())
    }

    /// What a pressed shortcut should be read as; `None` drops it.
    fn translate(&self, pressed: &str) -> Option<String> {
        if let Some(i) = (0..COMMANDS.len()).find(|&i| self.changed.contains_key(COMMANDS[i].0) && self.shortcut(i) == pressed) {
            return Some(COMMANDS[i].1.to_string());
        }
        let moved_away = COMMANDS.iter().any(|&(command, built_in)| built_in == pressed && self.changed.contains_key(command));
        (!moved_away).then(|| pressed.to_string())
    }
}

impl PhotoRustApp {
    fn keymap_file(&self) -> std::path::PathBuf {
        self.engine.config_store.path().with_file_name("shortcuts.json")
    }

    pub(super) fn load_keymap(&mut self) {
        if let Ok(text) = std::fs::read_to_string(self.keymap_file())
            && let Ok(changed) = serde_json::from_str(&text)
        {
            self.keymap.changed = changed;
        }
    }

    fn save_keymap(&mut self) {
        let saved = serde_json::to_string_pretty(&self.keymap.changed).map_err(std::io::Error::other).and_then(|text| std::fs::write(self.keymap_file(), text));
        if let Err(e) = saved {
            self.set_status(format!("Shortcuts were not saved: {e}"), true);
        }
    }

    /// Runs before any shortcut is read.
    pub(super) fn apply_keymap(&mut self, ctx: &egui::Context) {
        if let Some(index) = self.keymap.waiting {
            // The next key is the answer, and must not also act as a shortcut.
            let pressed = ctx.input_mut(|i| {
                let found = i.events.iter().find_map(|e| match e {
                    Event::Key { key, pressed: true, modifiers, .. } => Some((*key, *modifiers)),
                    _ => None,
                });
                i.events.retain(|e| !matches!(e, Event::Key { .. }));
                found
            });
            if let Some((key, modifiers)) = pressed {
                self.keymap.waiting = None;
                if key != Key::Escape {
                    match self.keymap.assign(index, &name(key, modifiers)) {
                        Ok(()) => self.save_keymap(),
                        Err(e) => self.set_status(e, true),
                    }
                }
            }
            return;
        }
        if self.keymap.changed.is_empty() || ctx.wants_keyboard_input() {
            return;
        }
        let keymap = &self.keymap;
        ctx.input_mut(|i| {
            let mut held = None;
            i.events.retain_mut(|event| {
                let Event::Key { key, physical_key, pressed: true, modifiers, .. } = event else { return true };
                let Some((to, m)) = keymap.translate(&name(*key, *modifiers)).and_then(|s| parse(&s)) else { return false };
                if (to, m) != (*key, *modifiers) {
                    (*key, *physical_key, *modifiers) = (to, None, m);
                    held = Some(m);
                }
                true
            });
            if let Some(m) = held {
                i.modifiers = m;
            }
        });
    }

    pub(super) fn render_keymap(&mut self, ctx: &egui::Context) {
        if !self.keymap.open {
            return;
        }
        let (mut open, mut reset) = (true, false);
        egui::Window::new("Keyboard Shortcuts").open(&mut open).resizable(false).collapsible(false).show(ctx, |ui| {
            ui.set_width(320.0);
            ui.label("Click a shortcut, then press the new keys. Esc cancels. Menus still show the built-in keys.");
            egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                egui::Grid::new("shortcuts").num_columns(2).striped(true).show(ui, |ui| {
                    for (i, (command, _)) in COMMANDS.iter().enumerate() {
                        ui.label(*command);
                        let shown = if self.keymap.waiting == Some(i) { "Press keys\u{2026}" } else { self.keymap.shortcut(i) };
                        if ui.button(shown).clicked() {
                            self.keymap.waiting = Some(i);
                        }
                        ui.end_row();
                    }
                });
            });
            reset = ui.button("Reset All").clicked();
        });
        if reset {
            self.keymap.changed.clear();
            self.save_keymap();
        }
        self.keymap.open = open;
        if !open {
            self.keymap.waiting = None;
        }
    }
}
