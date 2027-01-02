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
- [x] Document tab close button
- [x] Menu order File Edit Image Layer Type Select Filter View Window Help
- [x] Toolbar order and two columns as in screen 02: grouped tools open on right-click; no mixer brush, quick mask or screen mode

## Batch 3: documents
- [x] Image > Image Size (Ctrl+Alt+I)
- [x] Image > Canvas Size (Ctrl+Alt+C) with anchor
- [x] File > Save As to a chosen file
- [x] File > Export As (Ctrl+Alt+Shift+W) with JPEG quality
- [x] Open and export WebP, TIFF, BMP, GIF
- [x] Open and save PSD: 8-bit RGB layers, masks, groups, blend modes
- [ ] PSD: keep type, layer effects and adjustment layers; 16-bit and CMYK files
- [x] Several documents open in tabs

## Batch 4: editing
- [x] Layer masks
- [x] Layer groups (Ctrl+G), one level deep
- [x] Gradient tool: linear, foreground to background
- [x] Rotate in Free Transform (drag outside the box, Shift snaps to 15°)
- [x] Rotate View (R), which then takes R from the rectangle tool
- [x] Dodge, Burn, Sponge (O); shapes are on U
- [x] Blur, Sharpen, Smudge
- [x] Healing brush
- [x] Brush tips, flow, smoothing: round and square tips; no preset picker
- [x] History panel steps are clickable, with named steps
- [x] Adjustment layers: Levels, Curves, Hue/Saturation, Invert, Desaturate
- [x] Type: wrapping text boxes, drawn by dragging the Type tool (rotation works through Free Transform); no resize handles yet
- [x] Pen and Paths: one work path, straight and curved sides, path to selection (set_path, path_to_selection, clear_path commands); no Paths panel, handle editing, path saving or other pen tools
- [x] Warp: custom 4 by 4 mesh (warp command); no presets (cylinder and others) or splits; masks do not bend
- [x] Channels panel shows real channels (view with Ctrl+2 to 5)

## Batch 5: rest of the reference
- [x] Icon strip beside the panels: History, Properties, Adjustments and Character; shows or hides the docked panel, no pop-out
- [x] Top-right icons and search: search and workspace only; sharing is out of scope
- [x] Layers right-click menu matches screen 71: no smart objects, artboards, linking, PNG quick export or colour labels
- [x] Blend mode list matches screen 74
- [x] Quick compare: View > Quick Compare, left/right, top/bottom and single view against the picture as opened
- [x] Timelapse: start, pause, resume and MP4 export at 0.5x to 4x (timelapse_start, timelapse_pause, export_timelapse commands); no export preview or "Created with" mark, frames are not saved with the document
- [ ] Camera Raw Update 0.40.0: Filter > Camera Raw with white balance, light, vibrance and saturation (CameraRaw filter). 0.41.0 added sharpening and noise reduction. Other panels (curve, color mixer, effects, LUTs, masks) missing. 0.54.0: parametric curve and color mixer added as a second dialog, Filter > Camera Raw Curve and Mixer. 0.59.0: full-window workspace holding light, color, detail, curve, mixer and glow. 0.68.0: grain added to the workspace; LUTs and vignette missing.

## Batch 6: screens 82 to 99 (2026 video)
Where an item extends one above, it adds what the new screen shows.
- [x] Adjustment layer menu at the foot of Layers: Brightness/Contrast, Levels, Curves, Exposure, Hue/Saturation, Color Balance, Black & White, Photo Filter (82)
- [x] Color and vibrance adjustment: white balance, temperature, tint, vibrance, saturation (82, 83)
- [x] Layer mask properties: density, feather, Invert (97)
- [x] Layer mask: Select and Mask and Color Range buttons (97) 0.52.0: both buttons in Properties, both also in the Select menu.
- [x] Quick Selection tool with Enhance Edge and Sample All Layers (84) Update 0.42.0: Quick Selection tool done; Enhance Edge and Sample All Layers missing. 0.53.0: both options added.
- [x] Select Subject button in the selection options bar (84)
- [ ] Select Subject progress window with Cancel (85)
- [ ] Select and Mask workspace (84, 97) 0.52.0: dialog with smooth, feather, contrast, shift edge, preview and output to selection or mask. Edge detection, refine brush and view modes missing.
- [ ] New Document: preset tabs, resolution, color mode, bit depth, orientation, color profile (92)
- [x] Transform right-click menu: rotate 180 and 90 degrees, flip horizontal and vertical (94)
- [x] Crop ratio list: Original, 1:1, 4:5, 5:7, 2:3, 16:9 and print sizes (95)
- [x] History panel with thumbnail, named steps and snapshot button (99)
- [ ] Smart Objects: properties with size, position, angle, Edit Contents, Convert to Layers (98)
- [x] Add image button in the toolbar, "from device" only (91)

## Batch 7: screens 100 to 126 (2025 videos)
- [ ] Save format options: JPEG quality and progressive (105); JPEG XL and AVIF (102, 104); format list (103) Update 0.42.0: JPEG quality and progressive done in Export As. 0.51.0: format list done; AVIF and JPEG XL missing.
- [x] Documents tiled side by side (106)
- [ ] Camera Raw masks: subject, sky, background, brush, linear and radial gradient (107 to 109; extends Camera Raw) 0.56.0: linear and radial gradient masks (Filter > Camera Raw Mask); subject, sky, background and brush missing.
- [x] Character panel: leading, kerning, tracking, scale, baseline, style buttons (110, verify)
- [x] Filter > Blur submenu and Gaussian Blur dialog with preview box and radius (111, 112, verify)
- [x] Floating bar menu: hide, reset position, pin (115)
- [x] Adjust colors popup on the floating bar (116) 0.44.0: adds Light, Color and Vibrance, Hue/Saturation, Black & White or Invert as an adjustment layer.
- [x] Selection tool flyout: Object Selection, Quick Selection, Magic Wand (117); right-click the wand button (quick_select and object_select commands). Object Selection finds a subject on a fairly plain background only
- [x] Channels panel: RGB, Red, Green, Blue and saved masks with thumbnails (122)
- [x] Layer properties: W, H, X, Y, flip and align (123)
- [x] Layer properties: angle field and quick actions (123)

## Batch 8: screens 127 to 155 (GTA poster and 2027 videos)
Newer screens replace older ones: 140 replaces 98, 143 replaces 83, 146 replaces 108.
- [x] Gradient Map adjustment layer (127, 134)
- [x] Gradient editor: stops, opacity, presets, smoothness (128)
- [x] Gradient fill layer: style, angle, scale, reverse, dither (129, 134) Done: style, angle, scale, reverse (Layer menu). Missing: dither, multi-stop gradients. 0.50.0: dither and up to eight stops with opacity.
- [x] Gradient tool styles: linear, radial, angle, reflected, diamond (130, 131)
- [ ] Filter Gallery (132)
- [x] Clipping masks with Ctrl+Alt+G and the layer menu (133)
- [x] Alt+click between two layers to clip (133)
- [ ] Smart filters (133; needs Smart Objects)
- [x] Alt+click a mask to view it on the canvas (135)
- [x] Rotate View angle field and Reset View (136; extends Rotate View)
- [x] Brush preset picker (137; extends Brush tips) 0.43.0: Presets menu with eight fixed brushes; no search, folders or saved presets.
- [x] Grain adjustment layer: amount, size, roughness (138)
- [x] Font picker with search and classes (139): classes are guessed from the font name; no favourites or samples
- [ ] Smart Object file name and size (140, replaces 98)
- [x] Light adjustment layer: exposure, contrast, highlights, shadows, whites, blacks (141)
- [ ] Type properties: dynamic fit and path layouts (142)
- [x] White balance picker in Color and vibrance (143, replaces 83)
- [x] Layer groups: Pass Through blend mode and group opacity (144)
- [x] Customize the save format list (145; extends Save format options) 0.51.0: Preferences chooses which formats Export As lists.
- [ ] Camera Raw masks: objects, brush, linear, radial, range (146, replaces 108, 153, 154) 0.56.0: linear and radial (Filter > Camera Raw Mask). 0.57.0: luminance range (Camera Raw Range Mask). Objects, brush and color range missing. 0.60.0: both are in the Camera Raw workspace, one mask at a time, dragged on the preview. 0.61.0: several masks, movable dots. 0.62.0: brush mask (paint and erase). 0.67.0: color range mask; only objects is missing from this line.
- [x] Camera Raw glow: style, range, spread, warmth, direction (147) 0.55.0: Filter > Camera Raw Glow, Bloom and Motion; a separate dialog, no Softness slider.
- [ ] Camera Raw info panel and histogram readout (148) Update 0.43.0: RGB histogram done; info panel and readout missing. 0.55.0: RGB readout under the pointer and pixel size done; no camera data panel.
- [ ] Camera Raw floating histogram and scope menu (150, 151)
- [x] Crop tool flyout: Crop, Perspective Crop, Slice (152) Update 0.43.0: Crop and Perspective Crop done; Slice missing. 0.45.0: Slice added; slices export as PNG and are kept until the app closes.
- [x] Alpha channels: view, and save selection as channel (155)

## Batch 9: screens 156 to 196 (100 tricks video)
"verify" means part of it may already exist.
- [x] Edit > Fade after a filter or stroke (156)
- [ ] Filter > Liquify workspace (164) 0.46.0: brush tools done (forward warp, reconstruct, twirl, pucker, bloat, push left, freeze, thaw). Face-Aware Liquify missing.
- [x] High Pass and Minimum filters (166, 175): both filters work on layers; missing on 175: fractional radius, Preserve choice, use on masks Update 0.27.0: fractional radius and Preserve done. 0.41.0: both work on masks.
- [ ] Blur Gallery (179)
- [x] Puppet Warp (196; extends Warp) 0.47.0: Edit > Puppet Warp with draggable pins; no mesh display, pin rotation or pin depth.
- [x] Levels dialog, also on masks (173, verify): histogram, input and output levels, Auto; no presets, eyedroppers or single channels
- [ ] Black & White, Photo Filter and Color Lookup controls (176, 189, 177, verify) Update 0.27.0: Black & White sliders and Photo Filter controls done; Tint, Auto, B&W presets and Color Lookup missing. Update 0.32.0: Tint done. Update 0.43.0: Color Lookup loads a .cube file onto the layer; not an adjustment layer, no built-in tables. 0.44.0: B&W presets (in the dialog only, not in Properties) and Auto done.
- [x] Adjustments panel presets (185): named buttons, no thumbnails
- [ ] Camera Raw geometry (181; extends Camera Raw)
- [x] On-canvas brush size display and color picker (167, 180, verify)
- [x] Perspective crop with grid (168; extends Crop tool flyout) 0.43.0: click four corners, Enter; plain pixel layers only.
- [ ] Select and Mask workspace (172; same item as in Batch 6)
- [x] Noise gradient type (161; extends Gradient editor): randomize, roughness, restrict and transparency; no per-channel ranges
- [ ] Edit > Fill dialog, pattern fill layer and script patterns (169 to 171) Update 0.27.0: Fill dialog done; pattern fill and script patterns missing. 0.44.0: Define Pattern and Pattern in Edit > Fill done; pattern fill layer and script patterns missing.
- [x] Pattern Preview (174)
- [x] History snapshots (165; extends History panel)
- [x] Actions panel: record and play (190) 0.48.0: Window > Actions records filters, adjustments, fills, sizes, crop and layer commands; painting, moves and selections are not recorded, actions are saved since 0.49.0. Since 0.54.0 box and ellipse selections, Select All, Deselect, Inverse, Color Range and Select and Mask are recorded too.
- [x] Layer Style submenu and Drop Shadow settings (183, 194, verify): six effects, one of each
- [x] Layers panel options: thumbnail size and contents (192)
- [x] Search panel for tools and commands (184)
- [x] Character panel menu: faux bold, italic, caps (182, verify)
- [ ] Match Font, local fonts only (188)
- [x] Window > Arrange (160; extends tiled documents): vertical and horizontal tiles and tabs done; other layouts and Match Zoom/Location missing 0.50.0: grid layout and Match Zoom, Location and both done; 3-up stacked style layouts missing. 0.53.0: 3-up Stacked added; no floating windows.
- [x] Keyboard shortcuts editor (163, verify) 0.49.0: Edit > Keyboard Shortcuts for 28 tool and command keys; menu labels still show the built-in keys.
- [ ] View menu, including Flip Horizontal view (178, verify): Flip Horizontal, 200%, screen modes, New Guide, Clear Guides, Show Guides, Print Size, dragging, locking and Move tool snapping to guides done; proof missing
- [ ] Preferences: export and file handling (186, 191) 0.51.0: quick export format (PNG, JPEG, GIF), start in last export folder, format list. Metadata, color space and file saving options missing.
- [ ] Image > Mode: bit depth and color mode (193) 0.51.0: Image > Mode > Convert to Grayscale (a conversion, not a document mode). Bit depth and other modes missing.
- [x] PDF export, PDF presentation and batch Image Processor (157, 158, 162) 0.45.0: done in the File menu; presentation and processor take a folder.

## Why a professional would not mistake it for Photoshop
Audit of 2027-01-02 against docs/UI, offscreen renders and the code (not by ten people).
Items already listed above are not repeated. A box is ticked only when a test passes for it.
Photorust keeps its own name, logo and icons; the goal is the same layout and muscle memory.

### Anyone, in the first minute
- [x] Pasting makes a new layer
- [x] Ctrl+X cut, Copy Merged (Ctrl+Shift+C), Paste in Place, and Cut/Copy/Paste in the Edit menu (copied pixels and placement tested; the system clipboard itself only by hand)
- [x] Alt+click with the brush samples a color
- [x] Alt+right-drag alone resizes the brush
- [x] Arrow cursor over tools, panels and swatches
- [ ] Tool groups also open by press-and-hold (today right-click only)
- [ ] Options bar matches each tool: Move shows Auto-Select, Show Transform Controls and align buttons (02)
- [ ] Brush options: compact value fields with pop-up sliders, not five long sliders in a row
- [ ] Layers, Channels and Paths as one tab set that fills the right side (02); today many panels are stacked and Properties is cut off
- [ ] Paths tab
- [ ] Docked panels: collapse to icons with pop-out panels, drag to regroup
- [ ] Color panel shows a color field and hue strip (today one swatch and a hex code)
- [ ] Color Picker radio buttons for H, S, B, R, G, B, and Color Libraries
- [ ] Menus open with Photoshop's contents in Photoshop's order, with separators, submenu arrows and right-aligned shortcuts (items below)
- [x] 50 undo steps by default

### Menus that are missing expected entries
- [x] File: Open Recent, Close All, Revert, Save a Copy
- [x] File: Place Embedded (a pixel layer, not a Smart Object)
- [x] Edit: Stroke (centered on the edge, foreground color)
- [x] Edit: Toggle Last State (Ctrl+Alt+Z)
- [x] Edit: Transform submenu (Scale, Skew, Distort, Perspective)
- [x] Image: Crop, Trim, Reveal All, Auto Color (Trim has no options dialog)
- [x] Image: Duplicate
- [x] Layer: New Adjustment Layer, Layer Mask, Group, Arrange, Merge and Flatten entries (today six basic entries plus style)
- [x] Select: Reselect, Modify (Expand, Contract, Feather, Border, Smooth), Grow, Similar
- [x] Select: Save and Load Selection in the menu
- [x] Select: Transform Selection
- [ ] Select: All Layers
- [x] Filter: Motion Blur
- [x] Filter: Last Filter (Ctrl+Alt+F)
- [x] Filter: Surface Blur, Dust and Scratches
- [x] Filter: Radial Blur (spin and zoom), Smart Sharpen, Reduce Noise
- [x] Filter: Lens Blur, Lens Correction, Distort (Pinch, Ripple, Twirl), Render (Clouds)
- [ ] Filter: more Distort and Render entries
- [ ] Type: anti-aliasing, orientation, convert to shape, work path
- [x] Window: a show/hide entry for every panel
- [ ] Window: workspace presets, Reset Essentials
- [x] Search (Ctrl+F) finds the tools, filters and main menu commands
- [ ] Help and search reach every command

### Photographer and retoucher
- [ ] Open camera raw files (DNG, CR3, NEF, ARW) through Camera Raw
- [ ] Open HEIC, AVIF, SVG and JPEG XL
- [ ] 16-bit editing from end to end
- [ ] Color management: ICC profiles, embedded profile kept, proof colors
- [ ] Documents larger than 8192 px a side (a 45 MP photo is 8256 px wide)
- [ ] Patch tool, and Spot Healing and Healing that match texture and tone
- [ ] Camera Raw preview at full resolution (today at most 1200 px), LUTs, vignette

### Designer
- [ ] Shape layers that stay editable, with fill, stroke and corner radius
- [ ] Select several layers, move, align, distribute and link them
- [ ] Artboards
- [ ] Smart guides and measurements while dragging every kind of layer
- [ ] Glyphs, paragraph and character styles, OpenType features
- [ ] Layer styles: more than one of each effect

### Illustrator and digital painter
- [ ] Pen pressure and tilt from a tablet
- [ ] Brush Settings panel: shape dynamics, scattering, texture, dual brush, transfer
- [ ] Import ABR brush files; save brush presets
- [ ] Mixer Brush, symmetry painting
- [ ] Large brushes stay smooth on large documents (measure first)

### Brought back from the exclusions (offline, no credits)
Plain algorithms, no model download:
- [x] Content-Aware Fill: Edit > Content-Aware Fill on the selection
- [ ] Content-Aware Fill inside the Edit > Fill dialog, and a workspace with a sampling area
- [ ] Content-Aware Move and Content-Aware Scale
- [ ] Match Color (stands in for Harmonize)
- [ ] Denoise and sharpen without a model (stands in for AI Denoise and AI Sharpen)

Local models. Each needs a short proposal and your approval first (docs/PRODUCT_SCOPE_DECISIONS.md):
size, license, speed on this GPU and CPU fallback.
- [ ] Better Select Subject, Select Sky, background and People masks, also in Camera Raw
- [ ] Sky Replacement with your own or bundled free skies
- [ ] Super Resolution
- [ ] Remove reflections and distracting people

## Out of scope (needs an online service or paid credits)
Generative Fill, Expand, Upscale, Recompose and restyle; AI assistant; partner models; cloud processing
choices (86, 87); stock image browser; Generate Image and generative reference (91, 93, 96); AI edit
status; Generative Workspace (124 to 126); pattern from online libraries (195); sharing.
Parked, not online: the 3D viewer (119 to 121, a separate app) and Neural Filters (159).

## The "9 out of 10 cannot tell" gate
Tests cannot show this. Only people can:
- [ ] Ten Photoshop users each do the first-minute walk in both apps and list every difference
- [ ] At most one of the ten reports a difference that stops or slows them
