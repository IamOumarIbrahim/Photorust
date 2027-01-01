# Photorust

A lightweight desktop photo & layered canvas editor built with Rust and `eframe`/`egui`.

## Features

- **Project Management**: persistent local project index with search, create, open, rename, and delete.
- **Canvas Picker**: screen, social, print, and design presets plus custom dimensions (`16`–`8192` px) and solid/transparent backgrounds.
- **Layered Editor**: add, duplicate, delete, drag to reorder, lock, toggle visibility, adjust opacity, rename, and clear layers; align a layer to the canvas.
- **Tools**: Move, Hand, Zoom, Brush, Eraser, Flood Fill, Eyedropper, Rectangle, and Ellipse (outline or filled).
- **Workspace**: drag panel tabs to dock, tab or float them (blue highlight shows the landing spot), drag dividers to resize, collapse or close panels, and reopen or reset them from the Window menu. The layout is saved in `config.toml`.
- **Layers panel**: blend mode, opacity, fill, effect list with eyes, `fx` menu, and a right-click menu with copy/paste/clear style, Merge Visible and Flatten.
- **Layer Style**: double-click a layer row (the name itself renames). Blend mode, opacity, fill opacity, channels, Blend If, Stroke, Inner/Outer Glow, Inner/Drop Shadow and Color Overlay, with live preview. Greyed entries are not available yet.
- **Adjustments & Filters**: Brightness, Contrast, Saturation, Hue, Posterize, Threshold, Grayscale, Invert, Box Blur, Flip H/V.
- **Undo / Redo**: configurable history depth from `config.toml`.
- **Warp** (Edit > Warp): bend a pixel layer by dragging 16 mesh points; Enter applies, Esc cancels. No preset shapes or splits yet, and a layer mask does not bend with it.
- **Pen** (P): click for corners, drag for curves, click the first point to close. Drag a point to move it, Backspace removes the last one, Ctrl+Enter selects inside the path, Esc clears it. One path per document; it is not saved, not an undo step, and does not follow crop or resize. No handle editing after drawing and no Paths panel.
- **Timelapse** (Window > Timelapse): Start, Pause, then Export an MP4 at 0.5x to 4x (1x is 5 edits a second). One frame per edit, up to 2560 px, at most 3000 frames. Kept until the document is closed. Needs `ffmpeg`. Recording adds a delay to each edit on large pictures. No export preview.
- **Import / Export**: open or import PNG, JPEG, WebP, TIFF, BMP and GIF (first frame) (larger images keep their full size; the part outside the canvas is hidden, and Move or Free Transform brings it back); export to the same formats (transparency becomes white in JPEG). Drag image files onto the window to add layers.
- **Persistent Layout**: panel visibility, grid overlay, and dark/light theme saved to TOML config. View → Snap to Canvas (`snap` in the config) turns snapping on or off.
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
| `Ctrl+C` / `Ctrl+V` | Copy layer / Paste image onto layer |
| `Space` + drag | Pan the view |
| `M` / `C` | Marquee selection / Crop (`Enter` applies, `Esc` resets) |
| `Ctrl+A` / `Ctrl+D` / `Ctrl+Shift+I` | Select all / Deselect / Invert selection |
| `Alt` + drag (left or right button) | Brush/eraser size (sideways, doubles or halves every 100 px) and hardness (up softer, down harder) |
| `Shift` + drag corner | Free Transform without keeping the ratio |
| `Ctrl+S` | Save project |
| `Ctrl+O` | Open a picture |
| `Ctrl+Alt+I` / `Ctrl+Alt+C` | Image Size / Canvas Size |
| Wheel / `Ctrl`+wheel / `Alt`+wheel | Scroll / scroll sideways / zoom at the pointer |
| `Ctrl+0` / `Ctrl+1` | Fit on screen / 100% |
| `Ctrl+Shift+N` | New layer |
| `Ctrl+E` / `Ctrl+Shift+E` | Merge down / merge visible |
| `Ctrl+[` / `Ctrl+]` | Move layer down / up (`Shift`: to the end) |
| `0`-`9` | Opacity of the brush or layer |
| `Shift+[` / `Shift+]` | Brush hardness |
| `Ctrl+N` / `Ctrl+O` | New / Open, in its own tab |
| `Ctrl+Alt+G` | Create or release a clipping mask |
| `Ctrl+2` to `Ctrl+5` | Picture, Red, Green, Blue |
| `Ctrl+Shift+S` | Save As (PSD by default) |
| `Ctrl+Alt+Shift+W` | Export As (format, JPEG quality) |
| File > Open / Export As | PSD: layers, masks and groups (no effects or adjustments) |
| `Ctrl+G` / `Ctrl+Shift+G` | Group layer / ungroup |
| `Tab` | Hide or show tools and panels |
| `Shift+M` / `Shift+L` / `Shift+U` | Cycle marquee / lasso / shape tools |
| `Ctrl+Z` / `Ctrl+Y` | Undo / Redo |
| `Ctrl+W` | Close current project |
| `Ctrl+Q` | Quit application |
| `V` / `H` / `Z` / `U` | Move / Hand / Zoom / Last shape |
| `X` / `D` / `[` / `]` | Swap colors / Reset colors / Brush size |
| `Ctrl+T` / `Ctrl+J` / `Ctrl+R` | Transform / Duplicate layer / Rulers |
| `B` / `E` / `G` / `I` / `O` | Brush / Eraser / Gradient or Fill / Picker / Dodge |
| `Shift+G` / `Shift+O` | Gradient or Fill / Dodge, Burn, Sponge |

## Headless use

`cargo run --release --bin photorust-headless -- --data-dir /tmp/pr` reads one JSON command per
line and answers each with `{"ok":true,"result":...}` or `{"ok":false,"error":"..."}`. Without
`--data-dir` it uses the same projects folder as the app; do not edit a project in both at once.

```json
{"cmd":"create","name":"demo","width":640,"height":480,"background":[255,255,255,255]}
{"cmd":"begin_group"}
{"cmd":"add_layer","name":"Box"}
{"cmd":"draw_shape","layer":"layer-2","shape":"rect","x0":40,"y0":40,"x1":300,"y1":200,"color":[255,0,0,255],"filled":true}
{"cmd":"end_group"}
{"cmd":"export","path":"/tmp/pr/demo.png"}
```

Commands: create, open, save, export, state, preview, add_layer, delete_layer, move_layer,
set_locked, set_opacity, set_blend_mode, set_pass_through, group_layer, fade, snapshot, restore_snapshot, draw_shape, apply_filter, add_adjustment, undo, redo, begin_group, end_group.
The fields are defined in `src/command.rs`. Replacing an existing file or saved project needs
`"overwrite":true`.
