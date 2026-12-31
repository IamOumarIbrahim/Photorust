# Photorust

A lightweight desktop photo & layered canvas editor built with Rust and `eframe`/`egui`.

## Features

- **Project Management**: persistent local project index with search, create, open, rename, and delete.
- **Canvas Picker**: screen, social, print, and design presets plus custom dimensions (`16`–`8192` px) and solid/transparent backgrounds.
- **Layered Editor**: add, duplicate, delete, reorder, toggle visibility, adjust opacity, rename, and clear layers.
- **Tools**: Brush, Eraser, Flood Fill, Eyedropper, Rectangle, and Ellipse (outline or filled).
- **Adjustments & Filters**: Brightness, Contrast, Saturation, Grayscale, Invert, Box Blur, Flip H/V.
- **Undo / Redo**: configurable history depth from `config.toml`.
- **Import / Export**: import PNG/JPEG into a new layer; export flattened canvas as PNG or JPEG.
- **Persistent Layout**: panel visibility, grid overlay, and dark/light theme saved to TOML config.
- **Full UML Lifecycle**: Launch → Create/Open → Edit/Save (with timestamp) → Close Project (confirm + save prompt) → Close App (check active project + clean engine shutdown).

## Launch

After installing, launch from any terminal:

```bash
photorust
```

## Build & Install

```bash
cargo test
cargo install --path . --force
```

## Files & Storage

- Config: `~/.config/photorust/config.toml`
- Projects index & PNG layer data: `~/.local/share/photorust/`
- Completed UML diagram: [docs/architecture.puml](docs/architecture.puml)

## Keyboard Shortcuts

| Shortcut | Action |
| --- | --- |
| `Ctrl+N` | New project (Canvas Picker) |
| `Ctrl+S` | Save project |
| `Ctrl+Z` / `Ctrl+Y` | Undo / Redo |
| `Ctrl+W` | Close current project |
| `Ctrl+Q` | Quit application |
| `B` / `E` / `G` / `I` / `R` / `O` | Brush / Eraser / Fill / Picker / Rect / Ellipse |
