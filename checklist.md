# Parity checklist

Question: why would someone who knows Photoshop uninstall Photorust within a minute?
Reference: docs/UI screens and Photoshop's default Windows shortcuts. Offline features only.

## Sharpened brief

Audit Photorust as a first-time Photoshop user, starting from the reference screenshots and the
code, not from earlier summaries. Walk the first minute: open a photo, zoom and move around,
make a layer, paint, undo, resize, export. Fix what breaks muscle memory first. Prove each item
with a test that drives the real app and asserts Photoshop's behavior, then leave the last gate
to people who know Photoshop.

A box is ticked only when a test passes for it.

## Batch 1: muscle memory (keys and wheel)
- [x] Ctrl+O and File > Open open a picture as its own document
- [x] Wheel scrolls, Ctrl+wheel scrolls sideways, Alt+wheel zooms at the pointer
- [x] Ctrl+0 fits the real viewport
- [x] Ctrl+Shift+N new layer
- [x] Ctrl+E merges down, Ctrl+Shift+E merges visible
- [x] Ctrl+] and Ctrl+[ reorder the layer, with Shift to the top or bottom
- [x] Number keys set opacity, Shift+[ and Shift+] set hardness
- [x] Tab hides tools and panels
- [x] Shift+M, Shift+L, Shift+U cycle their tool groups

## Batch 2: window chrome
- [x] Status bar with zoom and document size
- [x] Document tab "name @ zoom (RGB/8)" with unsaved mark
- [ ] Document tab close button (built, not yet tested)
- [ ] Menu order File Edit Image Layer Type Select Filter View Window Help
- [ ] Toolbar order and two columns as in screen 02

## Batch 3: documents
- [x] Image > Image Size (Ctrl+Alt+I)
- [x] Image > Canvas Size (Ctrl+Alt+C) with anchor
- [ ] File > Save As to a chosen file, File > Export As (Ctrl+Alt+Shift+W) with quality
- [x] Open and export WebP, TIFF, BMP, GIF
- [ ] Open and save PSD
- [ ] Several documents open in tabs

## Batch 4: editing
- [ ] Layer masks
- [ ] Layer groups (Ctrl+G)
- [ ] Gradient tool
- [ ] Rotate in Free Transform
- [ ] Rotate View (R), which then takes R from the rectangle tool
- [ ] Dodge, Burn, Sponge (O), which then takes O from the ellipse tool
- [ ] Blur, Sharpen, Smudge
- [ ] Healing brush
- [ ] Brush tips, flow, smoothing
- [ ] History panel steps are clickable (verify)
- [ ] Adjustment layers
- [ ] Type: rotate and wrapping text boxes
- [ ] Pen and Paths
- [ ] Warp
- [ ] Channels panel shows real channels (verify)

## Batch 5: rest of the reference
- [ ] Icon strip beside the panels
- [ ] Top-right icons and search
- [ ] Layers right-click menu matches screen 71
- [ ] Blend mode list matches screen 74
- [ ] Quick compare
- [ ] Timelapse
- [ ] Camera Raw

## Out of scope (online or AI services)
Generative fill, upscale, recompose, restyle, AI assistant, partner models, sharing.

## The "9 out of 10 cannot tell" gate
Tests cannot show this. Only people can:
- [ ] Ten Photoshop users each do the first-minute walk in both apps and list every difference
- [ ] At most one of the ten reports a difference that stops or slows them
