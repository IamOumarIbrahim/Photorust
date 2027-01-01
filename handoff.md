# Handoff (2027-01-01)

Goal: match the reference screens in docs/UI (offline features only), with a movable, saveable workspace.

Done: New Document (floating 1280x720 window), filters and adjustments, selections, color picker,
workspaces, clone stamp with Healing option, Remove, editable type layers with per-character styles,
panel groups (Color, Swatches, Properties, Adjustments, Character, Paragraph, Layers, Channels,
History), layer masks, adjustment layers, layer groups, gradient, dodge/burn/sponge, several
documents in tabs, rotation in Free Transform, Export As, PSD open and save (src/psd.rs), Blur/Sharpen/Smudge, more adjustments, Type and Help menus, floating action bar, Select Subject, Remove Background, smart guides, Preferences.

Command API: src/command.rs (JSON commands over RustEngine), host src/bin/photorust-headless.rs,
tests in tests/commands.rs. addons/mcp/ holds only a Blood proof test. The GUI still calls engine
methods directly; only shape drawing was moved out of gui.rs for this.
Not covered by commands yet: painting and retouch tools, selections, masks, type, layer styles,
ungrouping, clipping, transforms, crop and sizes, paste. The socket host is not built.

Limits: Type is point text (no text box
wrapping). Bold and italic are imitated when a font has no such face.

Parity work: checklist.md holds the list and what is ticked. A box is ticked only with a passing test.

Not tested: File > Open through the real file dialog, the document tab close button, and the new
dialogs and wheel behaviour by hand.

Known gaps in new work: number keys give 10% steps only; merge down drops pixels outside the canvas;
Image Size does not scale layer style effects; GIF opens its first frame.

Latest: 0.24.0 added a gradient editor (Gradient tool > Edit Gradient; custom gradients are not saved between runs), a gradient command and horizontal tiles; not tried by hand. 0.23.0 added alpha channels (not kept in PSD), flip view, faux styles. Install with scripts/install.sh.

Next step: continue the checklist, adding each edit as a command with a test. Rotate View (src/view_turn.rs) is a view setting, so it has no command; rulers are hidden while turned.

Run: `cargo run --release`. Test: `cargo test`.
