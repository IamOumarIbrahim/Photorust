# Handoff (2027-01-02)

Goal: match the reference screens in docs/UI (offline features only), with a movable, saveable workspace.

Done: New Document (floating 1280x720 window), filters and adjustments, selections, color picker,
workspaces, clone stamp with Healing option, Remove, editable type layers with per-character styles,
panel groups (Color, Swatches, Properties, Adjustments, Character, Paragraph, Layers, Channels,
History), layer masks, adjustment layers, layer groups, gradient, dodge/burn/sponge, several
documents in tabs, rotation in Free Transform, Export As, PSD open and save (src/psd.rs), Blur/Sharpen/Smudge, more adjustments, Type and Help menus, floating action bar, Select Subject, Remove Background, smart guides, Preferences.

Command API: src/command.rs (JSON commands over RustEngine), host src/bin/photorust-headless.rs,
tests in tests/commands.rs. addons/mcp/ holds only a Blood proof test. The GUI still calls engine
methods directly; only shape drawing was moved out of gui.rs for this.
Not covered by commands yet: retouch tools other than clone and healing, selections, masks, type, layer styles,
ungrouping, clipping, transforms, crop and sizes, paste. The socket host is not built.

Limits: a text box cannot be resized
after it is drawn. Bold and italic are imitated when a font has no such face.

Parity work: checklist.md holds the list and what is ticked. A box is ticked only with a passing test.

Not tested: File > Open through the real file dialog, the document tab close button, and the new
dialogs and wheel behaviour by hand.

Known gaps in new work: number keys give 10% steps only; merge down drops pixels outside the canvas;
Image Size does not scale layer style effects; GIF opens its first frame.

Latest: 0.80.0. Search (src/search.rs, ENTRIES) covers tools, filters and main menu commands; a new command needs a line there. Not every menu entry is in it (view toggles, panels, layer mask, arrange, publish exports).

Before that: 0.79.0. Lens Blur, Lens Correction, Pinch, Ripple, Twirl, Clouds (src/filters_more.rs) and File > Place Embedded (a pixel layer, not a Smart Object). Filters not tried on a real photo, dialog of Place not by hand.

Before that: 0.78.0. Radial Blur (user approved moving its zoom probe), Smart Sharpen, Reduce Noise, Select > Transform Selection. Dragging and the filters on real photos not tried by hand.

Before that: 0.77.0. Surface Blur, Dust and Scratches.

Before that: 0.76.0. Edit > Transform > Skew, Distort, Perspective (src/distort.rs, command distort): corner handles only, pixel layers only, layer masks stay unbent. Dragging not tried by hand.

Before that: 0.75.0. Content-Aware Fill runs on its own thread in the GUI and is dropped if the layer changed meanwhile; Image > Duplicate; Toggle Last State. Not tried by hand.

Before that: 0.74.0. File > Open Recent (recent.json), Revert, Save a Copy, Close All (src/file_ops.rs; commands revert, save_copy). Save dialog and new menu entries not tried by hand.

Before that: 0.73.0. Edit > Content-Aware Fill (src/content_fill.rs, command content_aware_fill), Layer menu entries, Window panel toggles, Save/Load Selection, Last Filter. Menus and the fill were not checked by eye or by hand; the fill runs on the UI thread.

Before that: 0.72.1. Ctrl+Shift+B runs Auto Color

Before that: 0.72.0. Select Modify, Grow, Similar and Reselect; Edit Stroke; Image Crop, Trim, Reveal All and Auto Color; Motion Blur

Before that: 0.71.0. Cut, Copy Merged, Paste in Place, Alt+click color sampling, arrow cursor, 50 undo steps

Before that: 0.70.0. Paste makes a new layer (paste_as_layer); its test was changed, as the user allowed. checklist.md now has the audit section (added in 0.70.0) and the offline features brought back from the exclusions; local-model items need a proposal first.

Before that: 0.69.0. Double click on a centred Camera Raw slider or its name resets it.

Before that: 0.68.0. Camera Raw has a Grain section, applied last (Filter::Grain). Open on that checklist line: LUTs and vignette.

Before that: 0.67.0. Camera Raw color range mask (Filter::CameraRawColor), picked by clicking the preview. The user approved changing its half-strength check to between 100 and 200. Double-click slider reset is still in git stash awaiting approval to change its test input.

Before that: 0.66.0. Camera Raw preview zooms (Fit, 2x, 4x of the fitted size); scroll over it to move. The zoomed picture is the same preview of at most 1200 px. Scroll panning is not tested.

Before that: 0.65.0. Color picker has Add to Swatches; own swatches are saved in swatches.json beside config.toml, show in the picker and Swatches panel, and are deleted by right click. Not tried by hand.

Before that: 0.64.0. Color picker has CMYK readout (plain conversion), a swatch row and New/Current labels; Layers Panel Options is a menu icon; Add image no longer wraps. Gaussian Blur, Levels, picker and main window compared with refs 112, 173, 03, 02. Missing: Levels presets and eyedroppers, Add to Swatches, HSB radio modes. Color range mask still in git stash awaiting the test OK.

Before that: 0.63.0. Camera Raw rows have the name above, value right and a full-width slider; Exposure shows as a decimal; wider histogram; the brush trace has round ends. Brush replay from Actions is tested. The color range mask is in git stash, waiting for the user's OK to correct one expected value in its command test.

Before that: 0.62.0. Camera Raw has one brush mask (src/brush_mask.rs, command brush_adjust, Actions Step::BrushAdjust): paint and erase on the preview with exposure, contrast, temperature, saturation. No zoom in the workspace, brush size by slider only. Not tried by hand.

Before that: 0.61.0. Camera Raw takes several gradient and range masks (Add, select, Delete), applied in list order as one undo step; either dot of the selected gradient mask drags on its own. Not tried by hand.

Before that: 0.60.0. Camera Raw holds one mask, placed by dragging on the preview; the separate mask, curve and glow menu entries are gone (their filters remain for Actions and commands). A drag draws a new shape. Not tried by hand.

Before that: 0.59.0. Camera Raw is a full-window workspace (src/camera_raw_ui.rs): light, color, detail, curve, mixer and glow, one undo step. The preview is at most 1200 px and ignores the selection. Checked in an offscreen render, not by hand.

Before that: 0.58.0. Visual pass against docs/UI: Fill, Preferences (General and Export pages), Minimum, High Pass, Camera Raw sections and Select and Mask adjusted; checked in offscreen renders, not by hand. Only part of the references was compared.

Before that: 0.57.0. Filter > Camera Raw Range Mask (Filter::CameraRawRange), by luminance; no color range. Both mask dialogs checked in an offscreen render, not by hand.

Before that: 0.56.0. Filter > Camera Raw Mask (Filter::CameraRawMask): linear or radial mask with exposure, contrast, temperature, saturation. Applied to the pixels, not re-editable; points are set by sliders, not dragged. 

Before that: 0.55.0. Filter > Camera Raw Glow (Filter::CameraRawGlow); Camera Raw shows an RGB readout under the pointer. Neither checked on screen.

Before that: 0.54.0. Actions records box/ellipse selections (new mode, no feather), Select All, Deselect, Inverse, Color Range, Select and Mask. Filter > Camera Raw Curve and Mixer (Filter::CameraRawMix). Dialog not checked on screen.

Before that: 0.53.0. Quick Selection has Sample All Layers and Enhance Edge; Window > Arrange has 3-up Stacked. New Document (92) still needs engine support for color modes and bit depth. Options not checked by hand.

Before that: 0.52.0. Select and Mask and Color Range (src/refine.rs, src/refine_ui.rs; commands select_and_mask, color_range). Window not checked on screen; neither is recorded by Actions.

Before that: 0.51.0. Preferences has export location and the Export As format list; Image > Mode > Convert to Grayscale (command grayscale). Not checked on screen.

Before that: 0.50.0. Gradient fill layers have up to 8 stops, opacity and dither (Filter::GradientRamp; the old GradientFill still loads). Window > Arrange has a grid and Match Zoom/Location. Neither was checked on screen.

Before that: 0.49.0. Actions are saved (actions.json) and Edit > Keyboard Shortcuts remaps 28 keys (src/keymap.rs, shortcuts.json), both beside config.toml. The editor window was not checked on screen.

Before that: 0.48.0. Window > Actions (src/actions.rs wraps the engine edit methods as *_now; src/actions_ui.rs). A new edit method needs a Step there to be recorded. Actions are not saved to disk. Window not checked on screen.

Before that: 0.47.0. Edit > Puppet Warp (src/puppet.rs, pin mode in src/warp_ui.rs, puppet_warp command), rigid moving least squares over the whole layer. Locked Background is refused, as with Warp. Not tried by hand.

Before that: 0.46.0. Filter > Liquify (src/liquify.rs, src/liquify_ui.rs, liquify command). Preview is at most 1200 px; OK replays the strokes at full size on the UI thread. No Face-Aware, no zoom or pan in the workspace. Not tried by hand.

Before that: 0.45.0. PDF export, PDF presentation, Image Processor and slices (src/publish.rs, src/publish_ui.rs). The processor and presentation run on the UI thread, so large folders freeze the window. Folder and save dialogs not checked by hand.

Before that: 0.44.0. Define Pattern and pattern fill (src/pattern.rs; the pattern is kept until the app closes), B&W presets and Auto in the dialog, Adjust colors menu on the floating bar. New menus not checked on screen. Gradient dither not done: a new GradientFill field would stop saved projects loading.

Before that: 0.43.0. Brush Presets menu and Camera Raw histogram (src/extras_ui.rs), Color Lookup for .cube files (src/lut.rs), Perspective Crop in the Crop flyout (src/perspective.rs). Checked: presets button and histogram in offscreen renders; flyout tool, file dialog and corner dragging not by hand. The user wants bigger batches per turn.

Before that: 0.42.0. Quick Selection and Object Selection share the Magic Wand flyout (src/selection.rs quick and object). Export As has Progressive for JPEG (jpeg-encoder crate); plain Save As stays baseline. Not checked by hand. Next: brush preset picker (137).

Before that: 0.41.0. Camera Raw has sharpening and noise reduction (3x3 median). High Pass and Minimum work on layer masks; new add_mask and filter_mask commands. Not checked by hand.

Before that: 0.40.0. Filter > Camera Raw, basic sliders only (Filter::CameraRaw in src/filters.rs, reuses Vibrance and Light). It changes the layer pixels, so it cannot be re-edited. Dialog checked in an offscreen render, not by hand.

Before that: 0.39.0. Window > Timelapse (src/timelapse.rs, src/timelapse_ui.rs, three commands). Frames are held in memory; capture runs on the UI thread (about 0.2 s for a 12 MP frame in release, not counting compositing), so a background thread is the next improvement. Window checked in an offscreen render, not by hand.

Before that: 0.38.0. Pen tool (P): src/path.rs, src/pen_ui.rs, set_path, path_to_selection and clear_path commands. The path is not saved, not undone and does not follow crop or resize; no Paths panel. Checked in an offscreen render, not by hand.

Before that: 0.37.0. Edit > Warp, a 4 by 4 mesh (src/warp.rs, src/warp_ui.rs, warp command). No presets or splits; a layer mask stays unbent. Mesh checked in an offscreen render, not by hand.

Before that: 0.36.0. View > Quick Compare shows the picture as opened beside the edit; tools are off until Done or Esc. Not checked by eye.

Before that: 0.35.0. Dragging the Type tool on an empty spot draws a wrapping text box (add_text command). Not checked by eye.

Before that: 0.34.0. Brush and Eraser have Flow, Smoothing and a square tip; one stroke no longer passes its opacity (src/brush.rs, paint_stroke command). Not checked by eye.

Before that: 0.33.0. Healing Brush tool (Shift+J, clone_stroke command). Not checked by eye.

Before that: 0.32.0. Black & White has a Tint box and color (BlackWhiteTint filter). The default tint color is from memory; dialog not checked by eye.

Before that: 0.31.0. Guides are dragged from the rulers, moved with the Move tool, dragged off to delete, locked (Ctrl+Alt+;) and snapped to by moved layers (move_guide, remove_guide commands). Not checked by eye.

Before that: 0.30.0. Documents store a resolution (New Document, set_resolution command, saved with the project, not read from or written to PSD or image files) and View > Print Size uses it, taking the screen as 96 points per inch. Not checked by eye.

Before that: 0.29.0. Guides (View > Guides, Ctrl+;, add_guide and clear_guides commands), saved with the project, not in PSD; they follow crop, Image Size and Canvas Size but not Rotate Canvas. Not checked by eye.

Before that: 0.28.0. View > 200% and Screen Mode (F cycles, Esc leaves Full Screen); not checked by eye or with a real window.

Before that: 0.27.0. Black & White sliders, Photo Filter controls, Minimum radius and Preserve, Edit > Fill
dialog (Shift+F5), gradient fill layer. Dialogs for the first three checked in offscreen renders; Fill,
gradient fill and the Properties panel versions not checked by eye. The Photo Filter preset colors were
entered from memory, not verified against Photoshop. To render screens: add "wgpu" to egui_kittest
features and call Harness::render() in a temporary test. A saved workspace keeps its old panel sizes
until Reset Workspace.

Next step: continue the checklist, adding each edit as a command with a test. Rotate View (src/view_turn.rs) is a view setting, so it has no command; rulers are hidden while turned.

Run: `cargo run --release`. Test: `cargo test`.
