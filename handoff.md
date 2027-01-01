# Handoff (2027-01-01)

Goal: match the reference screens in docs/UI (offline features only), with a movable, saveable workspace.

Done: New Document (floating 1280x720 window), filters and adjustments, selections, color picker,
workspaces, clone stamp with Healing option, Remove, editable type layers with per-character styles,
panel groups (Color, Swatches, Properties, Adjustments, Character, Paragraph, Layers, Channels,
History), floating action bar, Select Subject, Remove Background, smart guides, Preferences.

Limits: Free Transform scales and moves type but does not rotate it. Type is point text (no text box
wrapping). Bold and italic are imitated when a font has no such face.

Not built: pen, paths, layer masks, gradients, warp, Camera Raw, quick compare, timelapse,
icon strip, top-right icons.

Next step: user testing, then layer masks.

Run: `cargo run --release`. Test: `cargo test`.
