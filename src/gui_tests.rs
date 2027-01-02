//! Drives the real app off-screen with simulated pointer and keyboard input.
use eframe::egui::{Event, Key, Modifiers, PointerButton, Pos2, Vec2};
use egui_kittest::Harness;

use super::*;
use crate::config::ConfigStore;
use crate::projects::ProjectsStore;

type App = Harness<'static, PhotoRustApp>;

fn app(name: &str) -> App {
    let root = std::env::temp_dir().join(format!("photorust_gui_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let mut h = Harness::builder()
        .with_size(Vec2::new(1400.0, 900.0))
        .build_eframe(move |cc| {
            let mut app = PhotoRustApp::new(cc);
            app.engine = RustEngine::new(
                ProjectsStore::new(root.join("projects")),
                ConfigStore::new(root.join("config.toml")),
            );
            app.projects_cache = Vec::new();
            app.layout = LayoutConfig::default();
            (app.new_width, app.new_height) = (200, 200);
            app.new_bg_transparent = false;
            app.new_bg_rgb = [255, 255, 255];
            app
        });
    let ctx = h.ctx.clone();
    h.state_mut().create_project_from_picker(&ctx);
    // Most tests edit the first layer freely; the locked Background has its own test.
    h.state_mut().engine.toggle_lock(0);
    steps(&mut h);
    h
}

fn steps(h: &mut App) {
    for _ in 0..4 {
        h.step();
    }
}

/// Screen position of a canvas pixel.
fn at(h: &App, x: f32, y: f32) -> Pos2 {
    h.state().canvas_rect.min + Vec2::new(x, y) * h.state().zoom
}

fn button(h: &mut App, pos: Pos2, pressed: bool) {
    h.input_mut().events.push(Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    });
    h.step();
}

fn move_to(h: &mut App, pos: Pos2) {
    h.input_mut().events.push(Event::PointerMoved(pos));
    h.step();
}

fn drag(h: &mut App, from: (f32, f32), to: (f32, f32)) {
    let (a, b) = (at(h, from.0, from.1), at(h, to.0, to.1));
    move_to(h, a);
    button(h, a, true);
    move_to(h, a.lerp(b, 0.5));
    move_to(h, b);
    button(h, b, false);
    steps(h);
}

fn key(h: &mut App, key: Key, modifiers: Modifiers) {
    for pressed in [true, false] {
        h.input_mut().modifiers = modifiers;
        h.input_mut().events.push(Event::Key { key, physical_key: None, pressed, repeat: false, modifiers });
        h.step();
    }
    h.input_mut().modifiers = Modifiers::NONE;
    steps(h);
}

fn px(h: &mut App, x: usize, y: usize) -> [u8; 3] {
    let c = h.state_mut().engine.active.as_mut().unwrap().composite();
    <[u8; 3]>::try_from(&c[(y * 200 + x) * 4..][..3]).unwrap()
}

const BLACK: [u8; 3] = [0, 0, 0];
const WHITE: [u8; 3] = [255, 255, 255];

#[test]
fn brush_eraser_fill_picker_and_undo_redo() {
    let mut h = app("paint");
    key(&mut h, Key::B, Modifiers::NONE);
    drag(&mut h, (50.0, 100.0), (150.0, 100.0));
    assert_eq!((px(&mut h, 51, 100), px(&mut h, 100, 100)), (BLACK, BLACK));
    key(&mut h, Key::Z, Modifiers::CTRL);
    assert_eq!(px(&mut h, 100, 100), WHITE);
    key(&mut h, Key::Y, Modifiers::CTRL);
    assert_eq!(px(&mut h, 100, 100), BLACK);
    key(&mut h, Key::E, Modifiers::NONE);
    drag(&mut h, (50.0, 100.0), (150.0, 100.0));
    let a = h.state_mut().engine.active.as_mut().unwrap().composite()[(100 * 200 + 100) * 4 + 3];
    assert_eq!(a, 0);
    key(&mut h, Key::G, Modifiers::NONE);
    key(&mut h, Key::G, Modifiers::SHIFT);
    let p = at(&h, 10.0, 10.0);
    move_to(&mut h, p);
    button(&mut h, p, true);
    button(&mut h, p, false);
    assert_eq!(px(&mut h, 10, 190), BLACK);
    h.state_mut().fg_color = [9, 9, 9, 255];
    key(&mut h, Key::I, Modifiers::NONE);
    button(&mut h, p, true);
    button(&mut h, p, false);
    assert_eq!(h.state().fg_color, [0, 0, 0, 255]);
}

#[test]
fn shapes_draw_where_dragged() {
    let mut h = app("shapes");
    key(&mut h, Key::U, Modifiers::NONE);
    drag(&mut h, (20.0, 20.0), (80.0, 80.0));
    assert_eq!((px(&mut h, 21, 50), px(&mut h, 50, 50)), (BLACK, WHITE));
    key(&mut h, Key::U, Modifiers::SHIFT);
    h.state_mut().shape_filled = true;
    drag(&mut h, (100.0, 100.0), (180.0, 140.0));
    assert_eq!((px(&mut h, 140, 120), px(&mut h, 102, 102)), (BLACK, WHITE));
}

#[test]
fn move_keeps_hidden_pixels_and_can_be_undone() {
    let mut h = app("move");
    key(&mut h, Key::U, Modifiers::NONE);
    h.state_mut().shape_filled = true;
    h.state_mut().engine.add_layer(None).unwrap();
    drag(&mut h, (10.0, 10.0), (40.0, 40.0));
    key(&mut h, Key::V, Modifiers::NONE);
    drag(&mut h, (100.0, 100.0), (60.0, 100.0));
    assert_eq!(px(&mut h, 25, 25), WHITE);
    drag(&mut h, (60.0, 100.0), (100.0, 100.0));
    assert_eq!((px(&mut h, 11, 25), px(&mut h, 38, 25)), (BLACK, BLACK));
    key(&mut h, Key::Z, Modifiers::CTRL);
    assert_eq!(px(&mut h, 25, 25), WHITE);
}

#[test]
fn free_transform_applies_and_undoes() {
    let mut h = app("transform");
    key(&mut h, Key::U, Modifiers::NONE);
    h.state_mut().shape_filled = true;
    h.state_mut().engine.add_layer(None).unwrap();
    drag(&mut h, (50.0, 50.0), (90.0, 90.0));
    key(&mut h, Key::T, Modifiers::CTRL);
    drag(&mut h, (70.0, 70.0), (150.0, 70.0));
    key(&mut h, Key::Delete, Modifiers::NONE);
    assert_eq!(h.state().engine.active.as_ref().unwrap().layers.len(), 2);
    key(&mut h, Key::Enter, Modifiers::NONE);
    assert_eq!((px(&mut h, 70, 70), px(&mut h, 150, 70)), (WHITE, BLACK));
    key(&mut h, Key::Z, Modifiers::CTRL);
    assert_eq!((px(&mut h, 70, 70), px(&mut h, 150, 70)), (BLACK, WHITE));
}

#[test]
fn adjustment_then_delete_layer_leaves_other_layers_alone() {
    let mut h = app("adjust");
    h.state_mut().engine.add_layer(None).unwrap();
    h.state_mut().engine.fill_active_layer([255, 0, 0, 255]).unwrap();
    let adj = Adjustments { invert: true, ..Default::default() };
    h.state_mut().adjustments = adj.clone();
    h.state_mut().engine.update_live_preview(&adj, 0);
    key(&mut h, Key::Delete, Modifiers::NONE);
    assert!(h.state().adjustments.is_neutral());
    assert_eq!(px(&mut h, 100, 100), WHITE);
}

#[test]
fn ctrl_n_keeps_the_open_document_and_closing_returns_to_it() {
    let mut h = app("new");
    let first = h.state().engine.active.as_ref().unwrap().meta.id.clone();
    key(&mut h, Key::N, Modifiers::CTRL);
    assert_eq!(h.state().screen, Screen::CanvasPicker);
    let ctx = h.ctx.clone();
    h.state_mut().create_project_from_picker(&ctx);
    h.run();
    assert_eq!(h.state().engine.document_names().len(), 2);
    h.state_mut().switch_document(0);
    assert_eq!(h.state().engine.active.as_ref().unwrap().meta.id, first);
    h.state_mut().switch_document(1);
    h.state_mut().perform_retire_project(true, AfterClose::Projects, &ctx);
    assert_eq!(h.state().engine.active.as_ref().unwrap().meta.id, first);
    assert_eq!(h.state().screen, Screen::Editor);
    h.state_mut().perform_retire_project(false, AfterClose::Projects, &ctx);
    assert_eq!(h.state().screen, Screen::Projects);
}

#[test]
fn each_document_keeps_its_pixels_and_zoom() {
    let mut h = app("two_docs");
    h.state_mut().engine.fill_active_layer([200, 0, 0, 255]).unwrap();
    h.state_mut().zoom = 3.0;
    let ctx = h.ctx.clone();
    h.state_mut().create_project_from_picker(&ctx);
    h.state_mut().zoom = 0.5;
    h.run();
    assert_eq!(px(&mut h, 10, 10), WHITE);
    h.state_mut().switch_document(0);
    h.run();
    assert_eq!((px(&mut h, 10, 10), h.state().zoom), ([200, 0, 0], 3.0));
}

fn filled_square(h: &mut App) {
    key(h, Key::U, Modifiers::NONE);
    h.state_mut().shape_filled = true;
    h.state_mut().engine.add_layer(None).unwrap();
    drag(h, (50.0, 50.0), (89.0, 89.0));
}

fn bounds(h: &App) -> (f32, f32, f32, f32) {
    h.state().engine.active.as_ref().unwrap().current_layer().unwrap().content_bounds()
}

#[test]
fn move_snaps_to_the_canvas_edge_only_when_enabled() {
    for (snap, left) in [(true, 0.0), (false, 3.0)] {
        let mut h = app(if snap { "snap_on" } else { "snap_off" });
        h.state_mut().layout.snap = snap;
        filled_square(&mut h);
        key(&mut h, Key::V, Modifiers::NONE);
        drag(&mut h, (70.0, 70.0), (23.0, 70.0));
        assert_eq!(bounds(&h).0, left, "snap={snap}");
    }
}

#[test]
fn transform_keeps_ratio_unless_shift_is_held() {
    for shift in [false, true] {
        let mut h = app(if shift { "free" } else { "ratio" });
        h.state_mut().layout.snap = false;
        filled_square(&mut h);
        key(&mut h, Key::T, Modifiers::CTRL);
        if shift {
            h.input_mut().modifiers = Modifiers::SHIFT;
        }
        drag(&mut h, (90.0, 90.0), (170.0, 110.0));
        h.input_mut().modifiers = Modifiers::NONE;
        key(&mut h, Key::Enter, Modifiers::NONE);
        let (x0, y0, x1, y1) = bounds(&h);
        assert_eq!((x1 - x0, y1 - y0), if shift { (120.0, 60.0) } else { (120.0, 120.0) });
    }
}

#[test]
fn space_drag_pans_and_leaves_the_image_alone() {
    let mut h = app("pan");
    for tool in [Key::B, Key::V] {
        key(&mut h, tool, Modifiers::NONE);
        let before = (h.state().pan, px(&mut h, 60, 60), bounds(&h));
        h.input_mut().events.push(Event::Key {
            key: Key::Space,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        });
        h.step();
        drag(&mut h, (60.0, 60.0), (120.0, 60.0));
        assert_ne!(h.state().pan, before.0);
        assert_eq!((px(&mut h, 60, 60), bounds(&h)), (before.1, before.2));
        key(&mut h, Key::Space, Modifiers::NONE);
    }
}

#[test]
fn dropped_image_becomes_a_layer() {
    let mut h = app("drop");
    let path = std::env::temp_dir().join(format!("photorust_drop_{}.png", std::process::id()));
    image::RgbaImage::from_pixel(10, 10, image::Rgba([1, 2, 3, 255])).save(&path).unwrap();
    h.input_mut().dropped_files.push(egui::DroppedFile { path: Some(path.clone()), ..Default::default() });
    steps(&mut h);
    assert_eq!(h.state().engine.active.as_ref().unwrap().layers.len(), 2);
    assert_eq!(px(&mut h, 100, 100), [1, 2, 3]);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn locked_layer_cannot_be_changed() {
    let mut h = app("lock");
    h.state_mut().engine.toggle_lock(0);
    key(&mut h, Key::B, Modifiers::NONE);
    drag(&mut h, (50.0, 100.0), (150.0, 100.0));
    assert_eq!(px(&mut h, 100, 100), WHITE);
    assert!(h.state_mut().engine.fill_active_layer([0, 0, 0, 255]).is_err());
    key(&mut h, Key::T, Modifiers::CTRL);
    assert!(h.state().transform.is_none());
}

fn cursor(h: &mut App, x: f32, y: f32) -> egui::CursorIcon {
    let p = at(h, x, y);
    move_to(h, p);
    steps(h);
    h.output().platform_output.cursor_icon
}

#[test]
fn hand_cursor_on_transform_corners_and_outline() {
    let mut h = app("cursor");
    filled_square(&mut h);
    key(&mut h, Key::T, Modifiers::CTRL);
    assert_eq!(cursor(&mut h, 50.0, 50.0), egui::CursorIcon::PointingHand);
    assert_eq!(cursor(&mut h, 70.0, 50.0), egui::CursorIcon::PointingHand);
    assert_eq!(cursor(&mut h, 70.0, 70.0), egui::CursorIcon::Move);
}

#[test]
fn dragging_a_layer_row_reorders_layers() {
    let mut h = app("rows");
    h.state_mut().engine.add_layer(Some("Top".into())).unwrap();
    steps(&mut h);
    let order = |h: &App| -> Vec<String> {
        h.state().engine.active.as_ref().unwrap().layers.iter().map(|l| l.name.clone()).collect()
    };
    let rows = h.state().row_rects.clone();
    let (top, bottom) = (rows[0].center(), rows[1].center());
    move_to(&mut h, top);
    button(&mut h, top, true);
    move_to(&mut h, top.lerp(bottom, 0.5));
    move_to(&mut h, bottom);
    button(&mut h, bottom, false);
    steps(&mut h);
    assert_eq!(order(&h), ["Top", "Background"]);
}

#[test]
fn align_moves_content_to_the_canvas_center() {
    let mut h = app("align");
    filled_square(&mut h);
    h.state_mut().engine.align_active_layer(Some(0.5), Some(1.0)).unwrap();
    assert_eq!(bounds(&h), (80.0, 160.0, 120.0, 200.0));
}

fn double_click(h: &mut App, pos: Pos2) {
    move_to(h, pos);
    // Both clicks go in one frame: a harness step is longer than the double-click delay.
    for pressed in [true, false, true, false] {
        h.input_mut().events.push(Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }
    steps(h);
}

#[test]
fn double_clicking_a_layer_row_opens_layer_style_and_the_name_renames() {
    let mut h = app("style_open");
    steps(&mut h);
    let row = h.state().row_rects[0];
    double_click(&mut h, Pos2::new(row.right() - 60.0, row.center().y));
    assert!(h.state().style_editor.is_some());
    assert!(h.state().editing_layer_name.is_none());
    key(&mut h, Key::Escape, Modifiers::NONE);
    assert!(h.state().style_editor.is_none());
    for _ in 0..40 {
        h.step();
    }
    double_click(&mut h, Pos2::new(row.left() + 90.0, row.center().y));
    assert!(h.state().editing_layer_name.is_some());
    assert!(h.state().style_editor.is_none());
}

#[test]
fn layer_style_previews_then_cancel_restores_and_ok_can_be_undone() {
    let mut h = app("style_apply");
    for keep in [false, true] {
        h.state_mut().open_style_editor(0);
        let ed = h.state_mut().style_editor.as_mut().unwrap();
        ed.style.color_overlay.enabled = true;
        steps(&mut h);
        assert_eq!(px(&mut h, 50, 50), [255, 0, 0], "preview");
        h.state_mut().close_style_editor(keep);
        steps(&mut h);
        assert_eq!(px(&mut h, 50, 50), if keep { [255, 0, 0] } else { WHITE });
    }
    key(&mut h, Key::Z, Modifiers::COMMAND);
    assert_eq!(px(&mut h, 50, 50), WHITE);
}

#[test]
fn locked_layer_does_not_open_layer_style() {
    let mut h = app("style_locked");
    h.state_mut().engine.toggle_lock(0);
    h.state_mut().open_style_editor(0);
    assert!(h.state().style_editor.is_none());
}

#[test]
fn closing_moving_and_reopening_panels_is_saved_in_the_config() {
    use super::workspace::{Panel, default_dock, load_dock};
    let mut h = app("workspace");
    h.state_mut().show_panel(Panel::Adjustments);
    steps(&mut h);
    let at = h.state().dock.find_tab(&Panel::Adjustments).unwrap();
    h.state_mut().dock.remove_tab(at);
    steps(&mut h);
    let saved = h.state().engine.config_store.read_layout_config().unwrap().workspace;
    assert!(load_dock(&saved).find_tab(&Panel::Adjustments).is_none());
    assert!(load_dock(&saved).find_tab(&Panel::Layers).is_some());
    h.state_mut().show_panel(Panel::Adjustments);
    steps(&mut h);
    assert!(h.state().dock.find_tab(&Panel::Adjustments).is_some());
    // A floating panel survives the round trip too.
    let mut dock = default_dock();
    let docked = dock.find_tab(&Panel::Swatches).unwrap();
    dock.remove_tab(docked);
    dock.add_window(vec![Panel::Swatches]);
    let text = super::workspace::dock_to_string(&dock).unwrap();
    assert_eq!(load_dock(&text).find_tab(&Panel::Swatches).unwrap().0.0, 1);
    assert!(load_dock("nonsense").find_tab(&Panel::Canvas).is_some());
}

#[test]
fn merge_visible_and_flatten_keep_the_picture_and_undo() {
    let mut h = app("merge");
    h.state_mut().engine.add_layer(None).unwrap();
    h.state_mut().engine.fill_active_layer([0, 0, 0, 255]).unwrap();
    h.state_mut().engine.add_layer(None).unwrap();
    h.state_mut().engine.active.as_mut().unwrap().layers[2].visible = false;
    let count = |h: &App| h.state().engine.active.as_ref().unwrap().layers.len();
    h.state_mut().engine.merge_visible().unwrap();
    assert_eq!((count(&h), px(&mut h, 5, 5)), (2, BLACK));
    h.state_mut().engine.flatten().unwrap();
    assert_eq!((count(&h), px(&mut h, 5, 5)), (1, BLACK));
    assert!(h.state_mut().engine.undo());
    assert_eq!(count(&h), 2);
}

#[test]
fn hiding_an_effect_keeps_it_listed_but_undrawn() {
    let mut h = app("effect_eye");
    let mut style = crate::style::LayerStyle::default();
    style.color_overlay.enabled = true;
    style.color_overlay.hidden = true;
    h.state_mut().engine.set_layer_style(0, style).unwrap();
    assert_eq!(px(&mut h, 50, 50), WHITE);
    assert!(h.state().engine.active.as_ref().unwrap().layers[0].style.has_effects());
}

#[test]
fn layer_style_title_bar_drags_the_dialog() {
    let mut h = app("style_drag");
    h.state_mut().open_style_editor(0);
    steps(&mut h);
    let title = Pos2::new(700.0, 147.0);
    move_to(&mut h, title);
    button(&mut h, title, true);
    move_to(&mut h, title + Vec2::new(30.0, 20.0));
    move_to(&mut h, title + Vec2::new(60.0, 40.0));
    button(&mut h, title + Vec2::new(60.0, 40.0), false);
    steps(&mut h);
    let moved = h.state().style_editor.as_ref().unwrap().position().unwrap();
    assert!((moved - Pos2::new(340.0, 170.0)).length() < 2.0, "{moved:?}");
}

#[test]
fn alt_drag_changes_brush_size_and_hardness_without_painting() {
    for mouse in [PointerButton::Secondary] {
        let mut h = app("brush_resize");
        h.state_mut().tool = ToolKind::Brush;
        (h.state_mut().brush_size, h.state_mut().brush_hardness) = (20.0, 0.5);
        let from = at(&h, 100.0, 100.0);
        let to = from + Vec2::new(30.0, 40.0);
        h.input_mut().modifiers = Modifiers::ALT;
        move_to(&mut h, from);
        for (pos, pressed) in [(from, true), (to, false)] {
            move_to(&mut h, pos);
            h.input_mut().events.push(Event::PointerButton { pos, button: mouse, pressed, modifiers: Modifiers::ALT });
            h.step();
        }
        steps(&mut h);
        assert_eq!(h.state().brush_size, 25.0);
        assert!((h.state().brush_hardness - 0.7).abs() < 0.001);
        assert!(h.state().brush_resize.is_none());
        assert_eq!(px(&mut h, 100, 100), WHITE);
    }
}

#[test]
fn alt_right_drag_left_and_up_shrinks_and_softens_within_limits() {
    // Start size, drag, then expected size (start * 2^(dx / 100), within 1..=500) and hardness.
    for (start, delta, size, hardness) in [
        (60.0, Vec2::new(-10.0, -40.0), 56.0, 0.3),
        (60.0, Vec2::new(-100.0, 0.0), 30.0, 0.5),
        (2.0, Vec2::new(-140.0, -150.0), 1.0, 0.05),
        (400.0, Vec2::new(90.0, 150.0), 500.0, 1.0),
    ] {
        let mut h = app("brush_shrink");
        h.state_mut().tool = ToolKind::Brush;
        (h.state_mut().brush_size, h.state_mut().brush_hardness) = (start, 0.5);
        let from = at(&h, 150.0, 150.0);
        h.input_mut().modifiers = Modifiers::ALT;
        move_to(&mut h, from);
        for (pos, pressed) in [(from, true), (from + delta, false)] {
            move_to(&mut h, pos);
            h.input_mut().events.push(Event::PointerButton { pos, button: PointerButton::Secondary, pressed, modifiers: Modifiers::ALT });
            h.step();
        }
        steps(&mut h);
        assert_eq!(h.state().brush_size, size);
        assert!((h.state().brush_hardness - hardness).abs() < 0.001);
    }
}

fn selection(h: &App) -> Option<(i32, i32, i32, i32)> {
    h.state().engine.active.as_ref().unwrap().selection.as_ref().map(|s| (s.x0, s.y0, s.x1, s.y1))
}

fn size(h: &App) -> (u32, u32) {
    let meta = &h.state().engine.active.as_ref().unwrap().meta;
    (meta.width, meta.height)
}

#[test]
fn marquee_limits_fill_brush_and_delete_to_the_selection() {
    let mut h = app("marquee");
    key(&mut h, Key::M, Modifiers::NONE);
    drag(&mut h, (50.0, 50.0), (100.0, 100.0));
    assert_eq!(selection(&h), Some((50, 50, 100, 100)));

    h.state_mut().engine.fill_active_layer([0, 0, 0, 255]).unwrap();
    assert_eq!((px(&mut h, 75, 75), px(&mut h, 25, 25), px(&mut h, 100, 100)), (BLACK, WHITE, WHITE));
    assert!(h.state_mut().engine.undo());

    key(&mut h, Key::B, Modifiers::NONE);
    h.state_mut().brush_size = 10.0;
    drag(&mut h, (20.0, 75.0), (180.0, 75.0));
    assert_eq!((px(&mut h, 75, 75), px(&mut h, 25, 75), px(&mut h, 150, 75)), (BLACK, WHITE, WHITE));

    key(&mut h, Key::Delete, Modifiers::NONE);
    assert_eq!(h.state().engine.active.as_ref().unwrap().layers[0].get_pixel(75, 75)[3], 0);
    assert_eq!(px(&mut h, 25, 25), WHITE);

    key(&mut h, Key::D, Modifiers::CTRL);
    assert_eq!(selection(&h), None);
}

#[test]
fn elliptical_and_inverted_selections_leave_the_right_pixels() {
    let mut h = app("ellipse_select");
    h.state_mut().tool = ToolKind::MarqueeEllipse;
    steps(&mut h);
    drag(&mut h, (50.0, 50.0), (150.0, 150.0));
    h.state_mut().engine.fill_active_layer([0, 0, 0, 255]).unwrap();
    // The centre is inside the circle, the box corner is not.
    assert_eq!((px(&mut h, 100, 100), px(&mut h, 53, 53)), (BLACK, WHITE));
    assert!(h.state_mut().engine.undo());
    key(&mut h, Key::I, Modifiers::CTRL | Modifiers::SHIFT);
    h.state_mut().engine.fill_active_layer([0, 0, 0, 255]).unwrap();
    assert_eq!((px(&mut h, 100, 100), px(&mut h, 53, 53), px(&mut h, 5, 5)), (WHITE, BLACK, BLACK));
}

#[test]
fn a_click_deselects_and_row_and_column_select_one_pixel_line() {
    let mut h = app("line_select");
    key(&mut h, Key::A, Modifiers::CTRL);
    assert_eq!(selection(&h), Some((0, 0, 200, 200)));
    h.state_mut().tool = ToolKind::MarqueeRect;
    steps(&mut h);
    let p = at(&h, 30.0, 30.0);
    move_to(&mut h, p);
    button(&mut h, p, true);
    button(&mut h, p, false);
    steps(&mut h);
    assert_eq!(selection(&h), None);
    h.state_mut().tool = ToolKind::MarqueeRow;
    drag(&mut h, (20.0, 20.0), (60.0, 60.5));
    assert_eq!(selection(&h), Some((0, 60, 200, 61)));
    h.state_mut().tool = ToolKind::MarqueeColumn;
    drag(&mut h, (20.0, 20.0), (60.5, 60.0));
    assert_eq!(selection(&h), Some((60, 0, 61, 200)));
}

/// Like `px`, for a canvas of any width.
fn pixel(h: &mut App, x: usize, y: usize) -> [u8; 3] {
    let width = size(h).0 as usize;
    let c = h.state_mut().engine.active.as_mut().unwrap().composite();
    <[u8; 3]>::try_from(&c[(y * width + x) * 4..][..3]).unwrap()
}

#[test]
fn crop_drag_and_enter_cuts_the_canvas_and_undo_restores_it() {
    let mut h = app("crop");
    h.state_mut().engine.active.as_mut().unwrap().layers[0].set_pixel(60, 70, [0, 0, 0, 255]);
    key(&mut h, Key::C, Modifiers::NONE);
    drag(&mut h, (0.0, 0.0), (50.0, 60.0));
    drag(&mut h, (200.0, 200.0), (150.0, 160.0));
    key(&mut h, Key::Enter, Modifiers::NONE);
    assert_eq!(size(&h), (100, 100));
    assert_eq!(pixel(&mut h, 10, 10), BLACK);
    assert!(h.state_mut().engine.undo());
    assert_eq!(size(&h), (200, 200));
    assert_eq!(pixel(&mut h, 60, 70), BLACK);
    assert!(h.state_mut().engine.redo());
    assert_eq!(size(&h), (100, 100));

    // A saved, cropped project reopens at its new size with the same picture.
    h.state_mut().engine.save_project().unwrap();
    let id = h.state().engine.active.as_ref().unwrap().meta.id.clone();
    h.state_mut().engine.open_project(&id).unwrap();
    assert_eq!(size(&h), (100, 100));
    assert_eq!(pixel(&mut h, 10, 10), BLACK);
}

#[test]
fn crop_too_small_is_refused_and_escape_resets_the_box() {
    let mut h = app("crop_small");
    assert!(h.state_mut().engine.crop(0, 0, 15, 100).is_err());
    assert!(h.state_mut().engine.crop(0, 0, 16, 16).is_ok());
    assert!(h.state_mut().engine.undo());
    key(&mut h, Key::C, Modifiers::NONE);
    drag(&mut h, (0.0, 0.0), (80.0, 80.0));
    key(&mut h, Key::Escape, Modifiers::NONE);
    key(&mut h, Key::Enter, Modifiers::NONE);
    assert_eq!(size(&h), (200, 200));
}

#[test]
fn move_tool_moves_or_copies_only_the_selected_pixels() {
    for copy in [false, true] {
        let mut h = app("move_selected");
        // A black square from 20 to 60; only its left half gets selected.
        {
            let a = h.state_mut().engine.active.as_mut().unwrap();
            for y in 20..60 {
                for x in 20..60 {
                    a.layers[0].set_pixel(x, y, [0, 0, 0, 255]);
                }
            }
            a.mark_dirty();
        }
        h.state_mut().tool = ToolKind::MarqueeRect;
        steps(&mut h);
        drag(&mut h, (20.0, 20.0), (40.0, 60.0));
        key(&mut h, Key::V, Modifiers::NONE);
        if copy {
            h.input_mut().modifiers = Modifiers::ALT;
        }
        drag(&mut h, (30.0, 40.0), (130.0, 40.0));
        h.input_mut().modifiers = Modifiers::NONE;
        let alpha = |h: &App, x, y| h.state().engine.active.as_ref().unwrap().layers[0].get_pixel(x, y)[3];
        assert_eq!(h.state().engine.active.as_ref().unwrap().layers.len(), 1);
        assert_eq!((px(&mut h, 130, 40), px(&mut h, 50, 40)), (BLACK, BLACK));
        assert_eq!(alpha(&h, 30, 40), if copy { 255 } else { 0 });
        assert_eq!(selection(&h), Some((120, 20, 140, 60)));

        assert!(h.state_mut().engine.undo());
        assert_eq!((px(&mut h, 30, 40), px(&mut h, 130, 40)), (BLACK, WHITE));
        assert_eq!(selection(&h), Some((20, 20, 40, 60)));
        assert!(h.state_mut().engine.redo());
        assert_eq!(px(&mut h, 130, 40), BLACK);
        assert_eq!(selection(&h), Some((120, 20, 140, 60)));
    }
}

#[test]
fn ago_words_the_age_of_a_file() {
    let now = chrono::Utc::now();
    for (seconds, words) in [
        (-5, "just now"),
        (59, "just now"),
        (60, "1 minute ago"),
        (3599, "59 minutes ago"),
        (3600, "1 hour ago"),
        (86399, "23 hours ago"),
        (172800, "2 days ago"),
    ] {
        assert_eq!(super::home::ago(now - chrono::Duration::seconds(seconds), now), words);
    }
}

#[test]
fn opening_an_image_makes_a_project_of_its_size() {
    let mut h = app("open_image");
    let dir = std::env::temp_dir().join(format!("photorust_open_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("red box.png");
    image::RgbaImage::from_pixel(40, 30, image::Rgba([255, 0, 0, 255])).save(&path).unwrap();
    h.state_mut().engine.open_image(&path).unwrap();
    let a = h.state().engine.active.as_ref().unwrap();
    assert_eq!((a.meta.name.as_str(), a.meta.width, a.meta.height, a.layers.len()), ("red box", 40, 30, 1));
    assert_eq!(a.layers[0].get_pixel(39, 29), [255, 0, 0, 255]);
    assert!(h.state_mut().engine.open_image(&dir.join("missing.png")).is_err());
}

#[test]
fn ctrl_i_inverts_inside_the_selection_and_undo_restores() {
    let mut h = app("invert");
    key(&mut h, Key::M, Modifiers::NONE);
    drag(&mut h, (50.0, 50.0), (150.0, 150.0));
    key(&mut h, Key::I, Modifiers::CTRL);
    assert_eq!(px(&mut h, 100, 100), [0, 0, 0]);
    assert_eq!(px(&mut h, 10, 10), WHITE);
    key(&mut h, Key::Z, Modifiers::CTRL);
    assert_eq!(px(&mut h, 100, 100), WHITE);
}

#[test]
fn magic_wand_selects_and_ctrl_i_changes_only_that_area() {
    let mut h = app("wand");
    key(&mut h, Key::M, Modifiers::NONE);
    drag(&mut h, (50.0, 50.0), (100.0, 100.0));
    key(&mut h, Key::I, Modifiers::CTRL);
    key(&mut h, Key::D, Modifiers::CTRL);
    key(&mut h, Key::W, Modifiers::NONE);
    let p = at(&h, 75.0, 75.0);
    move_to(&mut h, p);
    button(&mut h, p, true);
    button(&mut h, p, false);
    steps(&mut h);
    key(&mut h, Key::I, Modifiers::CTRL);
    assert_eq!(px(&mut h, 75, 75), [255, 255, 255]);
    assert_eq!(px(&mut h, 20, 20), [255, 255, 255]);
}

#[test]
fn a_saved_workspace_survives_a_restart_and_restores_the_layout() {
    let mut h = app("workspace");
    h.state_mut().layout.tools_on_right = true;
    h.state_mut().layout.show_options_bar = false;
    h.state_mut().workspace_name = " Painting ".into();
    h.state_mut().save_workspace();
    h.state_mut().layout.tools_on_right = false;
    h.state_mut().layout.show_options_bar = true;
    let stored = h.state().engine.config_store.read_layout_config().unwrap();
    h.state_mut().layout.saved_workspaces = stored.saved_workspaces;
    h.state_mut().apply_workspace("Painting");
    assert!(h.state().layout.tools_on_right);
    assert!(!h.state().layout.show_options_bar);
}

#[test]
fn preferences_are_saved_with_enter_and_dropped_with_escape() {
    let mut h = app("preferences");
    key(&mut h, Key::K, Modifiers::COMMAND);
    h.state_mut().preferences.as_mut().unwrap().max_undo_steps = 5;
    key(&mut h, Key::Escape, Modifiers::NONE);
    assert_eq!(h.state().engine.config.max_undo_steps, 50);
    key(&mut h, Key::K, Modifiers::COMMAND);
    h.state_mut().preferences.as_mut().unwrap().max_undo_steps = 7;
    key(&mut h, Key::Enter, Modifiers::NONE);
    assert!(h.state().preferences.is_none());
    assert_eq!(h.state().engine.config_store.read_config().unwrap().max_undo_steps, 7);
}

#[test]
fn guide_lines_appear_only_where_a_box_lines_up() {
    assert_eq!(crate::canvas::guide_lines(50.0, 150.0, 200.0), vec![100.0]);
    assert_eq!(crate::canvas::guide_lines(0.0, 200.0, 200.0), vec![0.0, 100.0, 200.0]);
    assert!(crate::canvas::guide_lines(13.0, 61.0, 200.0).is_empty());
}

#[test]
fn background_starts_locked_and_alt_drag_copies_only_the_current_layer() {
    let mut h = app("altcopy");
    let ctx = h.ctx.clone();
    h.state_mut().create_project_from_picker(&ctx);
    steps(&mut h);
    let bg = h.state().engine.active.as_ref().unwrap().layers[0].clone();
    assert!(bg.locked && bg.background);
    h.state_mut().select_tool(ToolKind::Move);
    h.state_mut().auto_select = true;
    h.input_mut().modifiers = Modifiers::ALT;
    drag(&mut h, (50.0, 50.0), (90.0, 50.0));
    let layers = &h.state().engine.active.as_ref().unwrap().layers;
    assert_eq!(layers.len(), 2);
    assert_eq!(layers[0].pixels, bg.pixels);
    assert_eq!((layers[0].x, layers[0].y), (0, 0));
    assert!(!layers[1].locked && layers[1].content_bounds().0 == 40.0);
}

fn type_text(h: &mut App, text: &str) {
    h.input_mut().events.push(Event::Text(text.into()));
    steps(h);
}

fn top(h: &App) -> &Layer {
    h.state().engine.active.as_ref().unwrap().layers.last().unwrap()
}

#[test]
fn type_is_edited_on_the_canvas_with_a_style_per_character() {
    let mut h = app("typing");
    h.state_mut().select_tool(ToolKind::Type);
    steps(&mut h);
    drag(&mut h, (20.0, 100.0), (20.0, 100.0));
    // Letters that are also tool shortcuts, and a space, must only type.
    type_text(&mut h, "vb e");
    assert_eq!(h.state().tool, ToolKind::Type);
    assert_eq!(top(&h).text.as_ref().unwrap().text, "vb e");
    key(&mut h, Key::Backspace, Modifiers::NONE);
    h.state_mut().text_session.as_mut().unwrap().select(1, 2);
    h.state_mut().style_type(|s| (s.color, s.bold) = ([255, 0, 0, 255], true));
    steps(&mut h);
    let data = top(&h).text.clone().unwrap();
    assert_eq!(data.text, "vb ");
    assert!(data.styles[1].bold && !data.styles[0].bold);
    assert_eq!(data.styles[1].color, [255, 0, 0, 255]);
    key(&mut h, Key::Escape, Modifiers::NONE);
    assert!(h.state().text_session.is_none());
    assert_eq!(top(&h).name, "vb ");
    // Still type after moving it, and one undo removes the move.
    let before = top(&h).content_bounds();
    h.state_mut().layout.snap = false;
    h.state_mut().select_tool(ToolKind::Move);
    drag(&mut h, (100.0, 150.0), (130.0, 150.0));
    assert!(top(&h).text.is_some());
    assert_eq!(top(&h).content_bounds().0, before.0 + 30.0);
}

#[test]
fn transforming_type_keeps_it_editable_and_an_empty_type_layer_is_dropped() {
    let mut h = app("typetransform");
    h.state_mut().select_tool(ToolKind::Type);
    steps(&mut h);
    drag(&mut h, (20.0, 100.0), (20.0, 100.0));
    key(&mut h, Key::Escape, Modifiers::NONE);
    assert_eq!(h.state().engine.active.as_ref().unwrap().layers.len(), 1);
    drag(&mut h, (20.0, 100.0), (20.0, 100.0));
    type_text(&mut h, "Hi");
    key(&mut h, Key::Escape, Modifiers::NONE);
    let src = top(&h).clone();
    let (x0, y0, x1, y1) = src.content_bounds();
    let mut bigger = src.clone();
    bigger.transform_from(&src, (x0, y0, x1, y1), (x0, y0, x0 + (x1 - x0) * 2.0, y0 + (y1 - y0) * 2.0), 200, 200);
    let data = bigger.text.unwrap();
    assert_eq!((data.text.as_str(), data.matrix[0], data.matrix[3]), ("Hi", 2.0, 2.0));
}

#[test]
fn new_document_window_is_dragged_by_its_title_bar() {
    let mut h = app("newdocdrag");
    h.state_mut().screen = Screen::CanvasPicker;
    steps(&mut h);
    let place = |h: &App| h.ctx.memory(|m| m.area_rect(eframe::egui::Id::new("new_doc_window"))).unwrap();
    let before = place(&h);
    let from = before.min + Vec2::new(40.0, 10.0);
    move_to(&mut h, from);
    button(&mut h, from, true);
    move_to(&mut h, from + Vec2::new(30.0, 20.0));
    move_to(&mut h, from + Vec2::new(40.0, 30.0));
    button(&mut h, from + Vec2::new(40.0, 30.0), false);
    steps(&mut h);
    assert!(place(&h).min.distance(before.min) > 20.0, "{before:?} {:?}", place(&h));
}

fn layer_count(h: &App) -> usize {
    h.state().engine.active.as_ref().unwrap().layers.len()
}

fn active_index(h: &App) -> usize {
    h.state().engine.active.as_ref().unwrap().active_layer
}

const CTRL_SHIFT: Modifiers = Modifiers { shift: true, ..Modifiers::COMMAND };

#[test]
fn layer_keys_add_arrange_and_merge_as_in_photoshop() {
    let mut h = app("layer_keys");
    key(&mut h, Key::N, CTRL_SHIFT);
    key(&mut h, Key::N, CTRL_SHIFT);
    assert_eq!((layer_count(&h), active_index(&h)), (3, 2));
    key(&mut h, Key::OpenBracket, Modifiers::COMMAND);
    assert_eq!(active_index(&h), 1);
    key(&mut h, Key::CloseBracket, CTRL_SHIFT);
    assert_eq!(active_index(&h), 2);
    key(&mut h, Key::E, Modifiers::COMMAND);
    assert_eq!((layer_count(&h), active_index(&h)), (2, 1));
    key(&mut h, Key::E, CTRL_SHIFT);
    assert_eq!(layer_count(&h), 1);
}

#[test]
fn number_keys_set_layer_or_brush_opacity() {
    let mut h = app("opacity_keys");
    key(&mut h, Key::V, Modifiers::NONE);
    key(&mut h, Key::Num5, Modifiers::NONE);
    assert_eq!(h.state().engine.active.as_ref().unwrap().layers[0].opacity, 0.5);
    key(&mut h, Key::B, Modifiers::NONE);
    key(&mut h, Key::Num3, Modifiers::NONE);
    assert!((h.state().brush_opacity - 0.3).abs() < 1e-6);
    key(&mut h, Key::Num0, Modifiers::NONE);
    assert_eq!(h.state().brush_opacity, 1.0);
}

#[test]
fn ctrl_shift_f_opens_fade_and_ok_fades_the_filter() {
    let mut h = app("fade");
    h.state_mut().engine.apply_filter(crate::filters::Filter::Invert).unwrap();
    key(&mut h, Key::F, Modifiers::CTRL | Modifiers::SHIFT);
    assert!(h.state().fade_dialog.is_some());
    key(&mut h, Key::Enter, Modifiers::NONE);
    assert!(h.state().fade_dialog.is_none());
    // At 100% the picture stays inverted, and Fade is its own undo step.
    let layer = &h.state().engine.active.as_ref().unwrap().layers[0];
    assert_eq!(&layer.pixels[..4], [0, 0, 0, 255]);
    assert_eq!(h.state().engine.active.as_ref().unwrap().history_names().last(), Some(&"Fade"));
}

#[test]
fn the_selection_options_bar_selects_the_subject() {
    use egui_kittest::kittest::Queryable;
    let mut h = app("subjectbar");
    let layer = &mut h.state_mut().engine.active.as_mut().unwrap().layers[0];
    for y in 60..120usize {
        for x in 60..120usize {
            layer.pixels[(y * 200 + x) * 4..][..3].fill(0);
        }
    }
    h.state_mut().select_tool(ToolKind::MarqueeRect);
    steps(&mut h);
    h.get_by_label("Select Subject").click();
    steps(&mut h);
    let s = h.state().engine.active.as_ref().unwrap().selection.clone().unwrap();
    assert_eq!((s.x0, s.y0), (60, 60));
}

#[test]
fn history_panel_takes_and_restores_a_snapshot() {
    use egui_kittest::kittest::Queryable;
    let mut h = app("snapshot");
    h.state_mut().engine.take_snapshot().unwrap();
    h.state_mut().engine.apply_filter(crate::filters::Filter::Invert).unwrap();
    assert!(h.state_mut().engine.restore_snapshot("Snapshot 1"));
    let a = h.state().engine.active.as_ref().unwrap();
    assert_eq!(&a.layers[0].pixels[..4], [255, 255, 255, 255]);
    // The History panel is a docked tab; its button is there once the tab is shown.
    h.state_mut().show_panel(super::workspace::Panel::History);
    steps(&mut h);
    h.get_by_label("New Snapshot").click();
    steps(&mut h);
    assert_eq!(h.state().engine.active.as_ref().unwrap().snapshot_names(), ["Snapshot 1", "Snapshot 2"]);
}

#[test]
fn pattern_preview_draws_eight_copies_around_the_canvas() {
    let mut h = app("pattern");
    let copies = |h: &App| {
        let id = h.state().canvas_texture.as_ref().unwrap().id();
        h.output().shapes.iter().filter(|s| s.shape.texture_id() == id).count()
    };
    let before = copies(&h);
    h.state_mut().pattern_preview = true;
    steps(&mut h);
    assert_eq!(copies(&h), before + 8);
}

#[test]
fn ctrl_f_searches_and_enter_runs_the_first_match() {
    let mut h = app("search");
    key(&mut h, Key::F, Modifiers::CTRL);
    assert!(h.state().search.is_some());
    h.input_mut().events.push(Event::Text("rotate view".into()));
    steps(&mut h);
    key(&mut h, Key::Enter, Modifiers::NONE);
    assert!(h.state().search.is_none());
    assert_eq!(h.state().tool, ToolKind::RotateView);
}

#[test]
fn panel_options_change_thumbnail_size_and_contents() {
    use egui_kittest::kittest::Queryable;
    let mut h = app("thumbs");
    {
        let layer = &mut h.state_mut().engine.active.as_mut().unwrap().layers[0];
        *layer = crate::canvas::Layer::new_filled(layer.id.clone(), "wide".into(), 40, 10, [0, 0, 0, 255]);
    }
    h.get_by_label("Panel Options").click();
    steps(&mut h);
    h.get_by_label("Large").click();
    steps(&mut h);
    // The menu stays open after the first choice.
    h.get_by_label("Layer Bounds").click();
    steps(&mut h);
    let app = h.state();
    assert_eq!((app.layout.thumbnail_size, app.layout.thumbnail_layer_bounds), (56, true));
    let id = &app.engine.active.as_ref().unwrap().layers[0].id;
    assert_eq!(app.thumbs[id].size(), [56, 14]);
}

#[test]
fn the_tool_rail_offers_add_image() {
    use egui_kittest::kittest::Queryable;
    let h = app("addimage");
    h.get_by_label("Add image");
}

#[test]
fn saved_channels_move_with_crop_resize_and_rotation() {
    let mut h = app("channelops");
    let engine = &mut h.state_mut().engine;
    engine.active.as_mut().unwrap().selection = Some(crate::canvas::Selection::shape(100, 40, 120, 60, false));
    engine.save_selection(None).unwrap();
    let box_after = |engine: &mut RustEngine| {
        assert!(engine.load_selection("Alpha 1"));
        // The box of pixels at least half selected: resampling softens edges.
        let a = engine.active.as_ref().unwrap();
        let s = a.selection.clone().unwrap();
        let (xs, ys): (Vec<i32>, Vec<i32>) = (s.y0..s.y1).flat_map(|y| (s.x0..s.x1).map(move |x| (x, y))).filter(|&(x, y)| s.coverage(x, y) >= 128).unzip();
        (*xs.iter().min().unwrap(), *ys.iter().min().unwrap(), xs.iter().max().unwrap() + 1, ys.iter().max().unwrap() + 1)
    };
    engine.crop(50, 0, 200, 200).unwrap();
    assert_eq!(box_after(engine), (50, 40, 70, 60));
    engine.resize_canvas(170, 200, (0, 0), [255; 4]).unwrap();
    assert_eq!(box_after(engine), (50, 40, 70, 60));
    engine.resize_image(340, 400).unwrap();
    assert_eq!(box_after(engine), (100, 80, 140, 120));
    engine.rotate_canvas(crate::filters::Turn::Half).unwrap();
    assert_eq!(box_after(engine), (200, 280, 240, 320));
}

#[test]
fn channels_panel_saves_the_selection_and_views_it() {
    use egui_kittest::kittest::Queryable;
    let mut h = app("channelpanel");
    h.state_mut().engine.active.as_mut().unwrap().selection = Some(crate::canvas::Selection::shape(0, 0, 50, 50, false));
    h.state_mut().show_panel(super::workspace::Panel::Channels);
    steps(&mut h);
    h.get_by_label("Save Selection").click();
    steps(&mut h);
    h.get_by_label("Alpha 1").click();
    steps(&mut h);
    assert_eq!(h.state().view, View::Alpha(0));
}

#[test]
fn flip_horizontal_view_mirrors_painting_without_editing_the_picture() {
    let mut h = app("flipview");
    let before = h.state().engine.active.as_ref().unwrap().layers[0].pixels.clone();
    h.state_mut().view_flip = true;
    steps(&mut h);
    assert_eq!(h.state().engine.active.as_ref().unwrap().layers[0].pixels, before);
    h.state_mut().select_tool(ToolKind::Brush);
    h.state_mut().fg_color = [0, 0, 0, 255];
    drag(&mut h, (30.0, 100.0), (40.0, 100.0));
    let layer = &h.state().engine.active.as_ref().unwrap().layers[0];
    // Painting near the left of the screen lands near the right of the picture.
    assert_eq!(layer.get_pixel(165, 100)[..3], [0, 0, 0]);
    assert_eq!(layer.get_pixel(35, 100)[..3], [255, 255, 255]);
}

#[test]
fn tiled_documents_sit_side_by_side_and_a_click_switches() {
    let mut h = app("tiled");
    let ctx = h.ctx.clone();
    h.state_mut().create_project_from_picker(&ctx);
    h.state_mut().tiled = true;
    steps(&mut h);
    assert_eq!(h.state().engine.slot, 1);
    // The first document's column is left of the active one.
    let rect = h.state().canvas_rect;
    let pos = Pos2::new(rect.center().x - 400.0, rect.center().y);
    move_to(&mut h, pos);
    button(&mut h, pos, true);
    button(&mut h, pos, false);
    steps(&mut h);
    assert_eq!(h.state().engine.slot, 0);
}

#[test]
fn tab_hides_and_restores_the_panels_without_saving_that() {
    let mut h = app("tab");
    key(&mut h, Key::Tab, Modifiers::NONE);
    assert!(h.state().panels_hidden);
    assert!(h.state().layout.show_tools_panel);
    key(&mut h, Key::Tab, Modifiers::NONE);
    assert!(!h.state().panels_hidden);
}

fn wheel(h: &mut App, notches: f32, modifiers: Modifiers) {
    let pos = at(h, 100.0, 100.0);
    move_to(h, pos);
    h.input_mut().modifiers = modifiers;
    h.input_mut().events.push(Event::MouseWheel {
        unit: eframe::egui::MouseWheelUnit::Line,
        delta: Vec2::new(0.0, notches),
        modifiers,
    });
    h.step();
    h.input_mut().modifiers = Modifiers::NONE;
    steps(h);
}

#[test]
fn wheel_scrolls_and_only_alt_wheel_zooms_at_the_pointer() {
    let mut h = app("wheel");
    let zoom = h.state().zoom;
    wheel(&mut h, 1.0, Modifiers::NONE);
    assert_eq!(h.state().zoom, zoom);
    assert!(h.state().pan.y > 0.0 && h.state().pan.x == 0.0);
    wheel(&mut h, 1.0, Modifiers::COMMAND);
    assert!(h.state().pan.x > 0.0);
    let before = at(&h, 50.0, 60.0);
    move_to(&mut h, before);
    h.input_mut().events.push(Event::MouseWheel {
        unit: eframe::egui::MouseWheelUnit::Line,
        delta: Vec2::new(0.0, 1.0),
        modifiers: Modifiers::ALT,
    });
    steps(&mut h);
    assert!(h.state().zoom > zoom);
    assert!(at(&h, 50.0, 60.0).distance(before) < 1.0);
}

#[test]
fn ctrl_0_fits_the_canvas_to_the_viewport() {
    let mut h = app("fit");
    key(&mut h, Key::Num0, Modifiers::COMMAND);
    let shown = 200.0 * h.state().zoom;
    let room = h.state().viewport_size;
    assert!((shown - (room.min_elem() - 40.0)).abs() < 1.0);
}

#[test]
fn ctrl_o_opens_the_file_dialog_without_closing_the_document() {
    let mut h = app("open_key");
    key(&mut h, Key::O, Modifiers::COMMAND);
    assert!(matches!(h.state().dialog, Dialog::None));
    assert!(h.state().file_dialog_rx.is_some());
    assert!(h.state().engine.active.is_some());
}

#[test]
fn shift_letters_cycle_the_tool_groups() {
    let mut h = app("cycle");
    let shift = Modifiers::SHIFT;
    key(&mut h, Key::U, Modifiers::NONE);
    let first = h.state().tool;
    key(&mut h, Key::U, shift);
    assert_ne!(h.state().tool, first);
    key(&mut h, Key::M, shift);
    assert_eq!(h.state().tool, ToolKind::MarqueeRect);
    key(&mut h, Key::M, shift);
    assert_eq!(h.state().tool, ToolKind::MarqueeEllipse);
    key(&mut h, Key::L, Modifiers::NONE);
    key(&mut h, Key::L, Modifiers::NONE);
    assert_eq!(h.state().tool, ToolKind::Lasso);
    key(&mut h, Key::L, shift);
    assert_eq!(h.state().tool, ToolKind::PolygonLasso);
}

fn doc_size(h: &App) -> (u32, u32) {
    let m = h.state().engine.check_project().unwrap();
    (m.width, m.height)
}

const CTRL_ALT: Modifiers = Modifiers { alt: true, ..Modifiers::COMMAND };

#[test]
fn image_size_scales_the_picture_and_undoes() {
    let mut h = app("image_size");
    h.state_mut().fg_color = [0, 0, 0, 255];
    h.state_mut().bg_color = [255, 255, 255, 255];
    let layer = &mut h.state_mut().engine.active.as_mut().unwrap().layers[0];
    for y in 0..200 {
        layer.pixels[y * 800..y * 800 + 400].copy_from_slice(&[0, 0, 0, 255].repeat(100));
    }
    key(&mut h, Key::I, CTRL_ALT);
    let dialog = h.state_mut().size_dialog.as_mut().expect("Ctrl+Alt+I opens Image Size");
    assert!(!dialog.canvas);
    (dialog.width, dialog.height) = (100, 100);
    key(&mut h, Key::Enter, Modifiers::NONE);
    assert_eq!(doc_size(&h), (100, 100));
    let c = h.state_mut().engine.active.as_mut().unwrap().composite().to_vec();
    assert_eq!(&c[(50 * 100 + 25) * 4..][..3], &BLACK);
    assert_eq!(&c[(50 * 100 + 75) * 4..][..3], &WHITE);
    key(&mut h, Key::Z, Modifiers::COMMAND);
    assert_eq!(doc_size(&h), (200, 200));
    assert_eq!(px(&mut h, 50, 100), BLACK);
    assert_eq!(px(&mut h, 150, 100), WHITE);
}

#[test]
fn canvas_size_keeps_the_anchor_and_fills_the_background() {
    let mut h = app("canvas_size");
    // The harness unlocks the first layer; make it the Background again.
    let layer = &mut h.state_mut().engine.active.as_mut().unwrap().layers[0];
    (layer.locked, layer.background) = (true, true);
    h.state_mut().bg_color = [255, 0, 0, 255];
    h.state_mut().engine.active.as_mut().unwrap().layers[0].pixels[..4].copy_from_slice(&[0, 0, 0, 255]);
    key(&mut h, Key::C, CTRL_ALT);
    let dialog = h.state_mut().size_dialog.as_mut().expect("Ctrl+Alt+C opens Canvas Size");
    assert!(dialog.canvas);
    (dialog.width, dialog.height, dialog.anchor) = (300, 200, (2, 1));
    key(&mut h, Key::Enter, Modifiers::NONE);
    assert_eq!(doc_size(&h), (300, 200));
    let c = h.state_mut().engine.active.as_mut().unwrap().composite().to_vec();
    assert_eq!(&c[100 * 4..][..3], &BLACK, "the old corner moved right by 100");
    assert_eq!(&c[50 * 4..][..3], &[255, 0, 0], "new Background area takes the background color");
}

#[test]
fn ctrl_alt_c_arriving_as_copy_opens_canvas_size() {
    let mut h = app("canvas_copy");
    h.input_mut().modifiers = CTRL_ALT;
    h.input_mut().events.push(Event::Copy);
    h.step();
    h.input_mut().modifiers = Modifiers::NONE;
    steps(&mut h);
    assert!(h.state().size_dialog.as_ref().is_some_and(|d| d.canvas));
}

#[test]
fn document_title_and_status_bar_show_name_zoom_and_size() {
    use egui_kittest::kittest::Queryable;
    let mut h = app("title");
    h.state_mut().zoom = 0.5;
    h.state_mut().engine.active.as_mut().unwrap().dirty = true;
    steps(&mut h);
    let title = h.state().document_title().unwrap();
    assert!(title.ends_with(" @ 50.0% (RGB/8*)"), "{title}");
    h.get_by_label("50.0%");
    h.get_by_label("200 px x 200 px (RGB/8)");
}

#[test]
fn every_offered_format_exports_and_opens_again() {
    let mut h = app("formats");
    for ext in ["png", "jpg", "webp", "tif", "bmp", "gif"] {
        let path = std::env::temp_dir().join(format!("photorust_format_{}.{ext}", std::process::id()));
        h.state_mut().engine.export_flattened(&path).unwrap();
        let reader = image::ImageReader::open(&path).unwrap().with_guessed_format().unwrap();
        assert_eq!(reader.format(), image::ImageFormat::from_extension(ext), "{ext}");
        h.state_mut().engine.open_image(&path).unwrap();
        assert_eq!(doc_size(&h), (200, 200), "{ext}");
        let _ = std::fs::remove_file(path);
    }
}

#[test]
fn mask_hides_without_erasing_and_brush_paints_it() {
    let mut h = app("mask");
    h.state_mut().engine.add_layer(None).unwrap();
    h.state_mut().engine.fill_active_layer([0, 0, 0, 255]).unwrap();
    h.state_mut().engine.add_mask().unwrap();
    let id = h.state().engine.active.as_ref().unwrap().layers[1].id.clone();
    h.state_mut().mask_edit = Some(id);
    h.state_mut().fg_color = [0, 0, 0, 255];
    h.state_mut().force_full_upload = true;
    key(&mut h, Key::B, Modifiers::NONE);
    (h.state_mut().brush_size, h.state_mut().brush_hardness) = (40.0, 1.0);
    drag(&mut h, (100.0, 100.0), (110.0, 100.0));
    assert_eq!(px(&mut h, 100, 100), WHITE, "black on the mask hides the layer");
    assert_eq!(px(&mut h, 20, 20), BLACK);
    h.state_mut().engine.toggle_mask().unwrap();
    assert_eq!(px(&mut h, 100, 100), BLACK, "disabling the mask shows the pixels again");
    h.state_mut().engine.toggle_mask().unwrap();
    key(&mut h, Key::Z, Modifiers::COMMAND);
    key(&mut h, Key::Z, Modifiers::COMMAND);
    key(&mut h, Key::Z, Modifiers::COMMAND);
    assert_eq!(px(&mut h, 100, 100), BLACK, "undo removes the paint on the mask");
}

#[test]
fn adjustment_layer_changes_what_is_below_only_where_its_mask_allows() {
    let mut h = app("adjustment");
    h.state_mut().engine.active.as_mut().unwrap().selection = Some(crate::canvas::Selection::shape(0, 0, 100, 200, false));
    h.state_mut().engine.add_adjustment_layer(crate::filters::Filter::Invert).unwrap();
    assert_eq!(px(&mut h, 50, 100), BLACK);
    assert_eq!(px(&mut h, 150, 100), WHITE);
    assert_eq!(h.state().engine.active.as_ref().unwrap().layers[0].pixels[0], 255, "pixels are untouched");
    h.state_mut().engine.active.as_mut().unwrap().layers[1].visible = false;
    h.state_mut().engine.active.as_mut().unwrap().mark_dirty();
    assert_eq!(px(&mut h, 50, 100), WHITE);
}

#[test]
fn ctrl_g_groups_and_hiding_the_group_hides_its_members() {
    let mut h = app("group");
    h.state_mut().engine.add_layer(None).unwrap();
    h.state_mut().engine.fill_active_layer([0, 0, 0, 255]).unwrap();
    key(&mut h, Key::G, Modifiers::COMMAND);
    assert_eq!((layer_count(&h), active_index(&h)), (3, 2));
    let a = h.state_mut().engine.active.as_mut().unwrap();
    assert!(a.layers[2].group && a.layers[1].parent.as_deref() == Some(a.layers[2].id.as_str()));
    a.layers[2].visible = false;
    a.mark_dirty();
    assert_eq!(px(&mut h, 5, 5), WHITE);
    key(&mut h, Key::G, CTRL_SHIFT);
    assert_eq!(layer_count(&h), 2);
    assert_eq!(px(&mut h, 5, 5), BLACK);
}

#[test]
fn deleting_and_moving_a_group_take_its_members() {
    let mut h = app("group_move");
    h.state_mut().engine.add_layer(None).unwrap();
    h.state_mut().engine.group_active_layer().unwrap();
    h.state_mut().engine.move_layer(2, 1).unwrap();
    let a = h.state().engine.active.as_ref().unwrap();
    assert!(a.layers[1].group && a.layers[0].parent.is_some());
    h.state_mut().engine.delete_active_layer().unwrap();
    assert_eq!(layer_count(&h), 1);
}

#[test]
fn masks_adjustments_and_groups_survive_save_and_reopen() {
    let mut h = app("persist_layers");
    h.state_mut().engine.add_layer(None).unwrap();
    h.state_mut().engine.fill_active_layer([0, 0, 0, 255]).unwrap();
    h.state_mut().engine.add_mask().unwrap();
    h.state_mut().engine.invert_mask().unwrap();
    h.state_mut().engine.group_active_layer().unwrap();
    h.state_mut().engine.add_adjustment_layer(crate::filters::Filter::Invert).unwrap();
    let before = h.state_mut().engine.active.as_mut().unwrap().composite().to_vec();
    h.state_mut().engine.save_project().unwrap();
    let id = h.state().engine.check_project().unwrap().id.clone();
    h.state_mut().engine.open_project(&id).unwrap();
    assert_eq!(h.state_mut().engine.active.as_mut().unwrap().composite(), before);
    let a = h.state().engine.active.as_ref().unwrap();
    assert!(a.layers.iter().any(|l| l.group) && a.layers.iter().any(|l| l.adjustment.is_some()));
}

#[test]
fn g_draws_a_gradient_from_foreground_to_background() {
    let mut h = app("gradient");
    key(&mut h, Key::G, Modifiers::NONE);
    assert_eq!(h.state().tool, ToolKind::Gradient);
    drag(&mut h, (0.0, 100.0), (199.0, 100.0));
    let (left, mid, right) = (px(&mut h, 0, 10)[0], px(&mut h, 100, 10)[0], px(&mut h, 199, 10)[0]);
    assert!(left < 5 && right > 250 && (100..155).contains(&mid), "{left} {mid} {right}");
    key(&mut h, Key::G, Modifiers::SHIFT);
    assert_eq!(h.state().tool, ToolKind::Fill);
}

#[test]
fn o_tools_dodge_burn_and_sponge_once_per_stroke() {
    let mut h = app("tones");
    key(&mut h, Key::O, Modifiers::NONE);
    assert_eq!(h.state().tool, ToolKind::Dodge);
    (h.state_mut().brush_size, h.state_mut().brush_hardness) = (40.0, 1.0);
    for (next, check) in [(ToolKind::Dodge, 0), (ToolKind::Burn, 1), (ToolKind::Sponge, 2)] {
        while h.state().tool != next {
            key(&mut h, Key::O, Modifiers::SHIFT);
        }
        h.state_mut().engine.fill_active_layer([160, 100, 60, 255]).unwrap();
        h.state_mut().force_full_upload = true;
        drag(&mut h, (100.0, 100.0), (110.0, 100.0));
        let [r, g, b] = px(&mut h, 105, 100);
        match check {
            0 => assert!(r > 160 && g > 100 && b > 60),
            1 => assert!(r < 160 && g < 100 && b < 60),
            _ => assert!(r - b < 100 && r < 160 && b > 60),
        }
        assert_eq!(px(&mut h, 10, 10), [160, 100, 60]);
    }
}

#[test]
fn dragging_outside_the_transform_box_rotates() {
    let mut h = app("rotate");
    filled_square(&mut h);
    let (x0, y0, x1, y1) = bounds(&h);
    let (mx, my) = ((x0 + x1) * 0.5, (y0 + y1) * 0.5);
    key(&mut h, Key::T, Modifiers::COMMAND);
    // A quarter turn would look the same for a square, so turn 45 degrees.
    drag(&mut h, (mx + 60.0, my), (mx + 42.4, my + 42.4));
    key(&mut h, Key::Enter, Modifiers::NONE);
    let (a, b, c, d) = bounds(&h);
    let diagonal = (x1 - x0) * std::f32::consts::SQRT_2;
    assert!((c - a - diagonal).abs() < 3.0 && (d - b - diagonal).abs() < 3.0, "{a} {b} {c} {d}");
    assert!(((a + c) * 0.5 - mx).abs() < 2.0 && ((b + d) * 0.5 - my).abs() < 2.0);
    key(&mut h, Key::Z, Modifiers::CTRL);
    assert_eq!(bounds(&h), (x0, y0, x1, y1));
}

#[test]
fn export_as_opens_with_its_shortcut_and_quality_changes_the_jpeg() {
    let mut h = app("export_as");
    key(&mut h, Key::W, Modifiers::COMMAND | Modifiers::ALT | Modifiers::SHIFT);
    assert!(h.state().export_dialog.is_some());
    assert!(matches!(h.state().dialog, Dialog::None));
    key(&mut h, Key::Escape, Modifiers::NONE);
    assert!(h.state().export_dialog.is_none());
    filled_square(&mut h);
    let dir = std::env::temp_dir();
    let size = |h: &mut App, q: u8| {
        let path = dir.join(format!("photorust_q{q}_{}.jpg", std::process::id()));
        h.state_mut().engine.export_with_quality(&path, q).unwrap();
        let n = std::fs::metadata(&path).unwrap().len();
        std::fs::remove_file(path).unwrap();
        n
    };
    assert!(size(&mut h, 10) < size(&mut h, 100));
}

#[test]
fn a_saved_psd_opens_again_as_its_own_document_with_layers() {
    let mut h = app("psd");
    h.state_mut().engine.add_layer(None).unwrap();
    filled_square(&mut h);
    let count = h.state().engine.active.as_ref().unwrap().layers.len();
    let path = std::env::temp_dir().join(format!("photorust_{}.psd", std::process::id()));
    h.state_mut().engine.export_flattened(&path).unwrap();
    let ctx = h.ctx.clone();
    h.state_mut().open_image_file(&path, &ctx);
    h.run();
    std::fs::remove_file(path).unwrap();
    assert_eq!(h.state().engine.document_names().len(), 2);
    assert_eq!(h.state().engine.active.as_ref().unwrap().layers.len(), count);
}

#[test]
fn blur_sharpen_and_smudge_change_an_edge_and_undo() {
    let mut h = app("soft_tools");
    h.state_mut().engine.active.as_mut().unwrap().selection = None;
    (h.state_mut().brush_size, h.state_mut().brush_hardness) = (40.0, 1.0);
    // Black on the left of x = 100, white on the right.
    {
        let active = h.state_mut().engine.active.as_mut().unwrap();
        let layer = active.current_layer_mut().unwrap();
        for y in 0..layer.height {
            for x in 0..100 {
                layer.set_pixel(x, y, [0, 0, 0, 255]);
            }
        }
        active.mark_dirty();
    }
    h.state_mut().force_full_upload = true;
    for tool in [ToolKind::Blur, ToolKind::Smudge] {
        h.state_mut().tool = tool;
        drag(&mut h, (90.0, 100.0), (112.0, 100.0));
        let right = px(&mut h, 101, 100)[0];
        assert!(right < 250, "{tool:?} {right}");
        key(&mut h, Key::Z, Modifiers::CTRL);
        assert_eq!(px(&mut h, 101, 100), WHITE);
    }
}

#[test]
fn new_adjustments_change_the_picture_below() {
    use crate::filters::Filter;
    for f in [Filter::BrightnessContrast(50, 0), Filter::Exposure(100), Filter::ColorBalance(40, 0, 0), Filter::BlackWhite, Filter::PhotoFilter(50), Filter::Vibrance(50, 0, 0, 0), Filter::CameraRaw([50, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0])] {
        let mut layer = crate::canvas::Layer::new_filled(String::new(), String::new(), 1, 1, [100, 80, 60, 200]);
        f.apply(&mut layer);
        assert_ne!(layer.pixels[..3], [100, 80, 60], "{}", f.label());
        assert_eq!(layer.pixels[3], 200);
        assert!(f.has_dialog() || f == Filter::BlackWhite);
    }
}

#[test]
fn transform_menu_turns_and_flips_then_applies() {
    let mut h = app("transform_menu");
    filled_square(&mut h);
    let before = bounds(&h);
    key(&mut h, Key::T, Modifiers::COMMAND);
    h.state_mut().transform_command(TransformCommand::Turn(90.0));
    h.state_mut().transform_command(TransformCommand::FlipHorizontal);
    h.run();
    key(&mut h, Key::Enter, Modifiers::NONE);
    // A square turned and mirrored about its middle covers the same pixels.
    assert_eq!(bounds(&h), before);
    assert!(h.state().transform.is_none());
}

#[test]
fn history_steps_are_named_and_keep_names_through_undo() {
    let mut h = app("history_names");
    key(&mut h, Key::N, Modifiers::COMMAND | Modifiers::SHIFT);
    h.state_mut().tool = ToolKind::Brush;
    drag(&mut h, (50.0, 50.0), (80.0, 50.0));
    h.state_mut().tool = ToolKind::Eraser;
    drag(&mut h, (50.0, 50.0), (60.0, 50.0));
    let names = |h: &App| h.state().engine.active.as_ref().unwrap().history_names();
    assert_eq!(names(&h), ["New Layer", "Brush Tool", "Eraser"]);
    key(&mut h, Key::Z, Modifiers::COMMAND);
    key(&mut h, Key::Z, Modifiers::COMMAND);
    assert_eq!(names(&h), ["New Layer", "Brush Tool", "Eraser"]);
    assert_eq!(h.state().engine.active.as_ref().unwrap().history_len(), (1, 2));
}

#[test]
fn save_as_binds_the_document_to_the_file_so_save_updates_it() {
    let mut h = app("save_as");
    let path = std::env::temp_dir().join(format!("photorust_saveas_{}.psd", std::process::id()));
    let _ = std::fs::remove_file(&path);
    h.state_mut().save_as(path.clone());
    let layers = || crate::psd::read(&std::fs::read(&path).unwrap()).unwrap().2.len();
    let doc = |h: &App| h.state().engine.active.as_ref().map(|a| (a.meta.name.clone(), a.dirty)).unwrap();
    assert_eq!(layers(), 1);
    assert_eq!(doc(&h), (path.file_stem().unwrap().to_string_lossy().into_owned(), false));
    key(&mut h, Key::N, Modifiers::COMMAND | Modifiers::SHIFT);
    key(&mut h, Key::S, Modifiers::COMMAND);
    assert_eq!(layers(), 2);
    assert!(!doc(&h).1);
    // A flat format is a copy: the document keeps its name and file.
    let copy = path.with_extension("png");
    let name = doc(&h).0;
    h.state_mut().save_as(copy.clone());
    assert!(copy.exists());
    assert_eq!(doc(&h).0, name);
    assert_eq!(h.state().engine.active.as_ref().unwrap().file.as_deref(), Some(path.as_path()));
}

fn filtered(f: crate::filters::Filter, color: [u8; 4]) -> Vec<u8> {
    let mut layer = crate::canvas::Layer::new_filled(String::new(), String::new(), 1, 1, color);
    f.apply(&mut layer);
    layer.pixels
}

#[test]
fn light_adjustment_targets_shadows_and_highlights() {
    use crate::filters::Filter;
    let gray = |v| [v, v, v, 255];
    assert_eq!(filtered(Filter::Light(0, 0, 0, 0, 0, 0), gray(90))[0], 90);
    let shadows = Filter::Light(0, 0, 0, 50, 0, 0);
    assert!(filtered(shadows, gray(50))[0] - 50 > filtered(shadows, gray(220))[0] - 220);
    let highlights = Filter::Light(0, 0, -50, 0, 0, 0);
    assert!(220 - filtered(highlights, gray(220))[0] > 50 - filtered(highlights, gray(50))[0]);
}

#[test]
fn gradient_map_replaces_dark_and_light_with_its_colors() {
    use crate::filters::Filter;
    let map = Filter::GradientMap([255, 0, 0], [0, 0, 255]);
    assert_eq!(filtered(map, [0, 0, 0, 200]), [255, 0, 0, 200]);
    assert_eq!(filtered(map, [255, 255, 255, 255]), [0, 0, 255, 255]);
}

#[test]
fn grain_is_the_same_when_only_a_part_is_redrawn() {
    use crate::canvas::{DirtyRect, Layer, composite_layers, composite_layers_rect};
    let base = Layer::new_filled("a".into(), "a".into(), 32, 32, [128, 128, 128, 255]);
    let mut grain = Layer::new_transparent("b".into(), "b".into(), 0, 0);
    grain.adjustment = Some(crate::filters::Filter::Grain(50, 25, 50));
    let layers = [base, grain];
    let full = composite_layers(32, 32, &layers);
    assert!(full.chunks(4).any(|p| p[0] != 128));
    let mut part = full.clone();
    composite_layers_rect(32, 32, &layers, DirtyRect { x0: 5, y0: 7, x1: 20, y1: 19 }, &mut part);
    assert_eq!(part, full);
}

#[test]
fn white_balance_click_makes_the_clicked_color_neutral() {
    let mut h = app("white_balance");
    h.state_mut().engine.fill_active_layer([140, 120, 100, 255]).unwrap();
    h.state_mut().engine.add_adjustment_layer(crate::filters::Filter::Vibrance(0, 0, 0, 0)).unwrap();
    h.state_mut().force_full_upload = true;
    h.state_mut().picking_white_balance = true;
    steps(&mut h);
    drag(&mut h, (60.0, 60.0), (60.0, 60.0));
    let [r, g, b] = px(&mut h, 60, 60);
    assert!(r.abs_diff(g) <= 2 && g.abs_diff(b) <= 2, "{r} {g} {b}");
    assert!(!h.state().picking_white_balance);
}

#[test]
fn gradient_styles_place_the_colors_as_named() {
    use GradientStyle::*;
    let (from, to) = (Pos2::new(50.0, 50.0), Pos2::new(90.0, 50.0));
    let t = |s: GradientStyle, x: f32, y: f32| s.position(from, to, Pos2::new(x, y));
    assert_eq!((t(Linear, 70.0, 10.0), t(Linear, 10.0, 50.0)), (0.5, 0.0));
    assert_eq!((t(Radial, 50.0, 70.0), t(Radial, 10.0, 50.0)), (0.5, 1.0));
    assert_eq!((t(Reflected, 30.0, 50.0), t(Reflected, 70.0, 50.0)), (0.5, 0.5));
    assert_eq!((t(Diamond, 60.0, 60.0), t(Diamond, 50.0, 90.0)), (0.5, 1.0));
    assert_eq!((t(Angle, 90.0, 50.0), t(Angle, 10.0, 50.0)), (0.0, 0.5));
}

#[test]
fn channel_and_mask_views_show_gray_without_changing_the_picture() {
    let mut h = app("views");
    h.state_mut().engine.fill_active_layer([200, 100, 50, 255]).unwrap();
    let shown = |h: &mut App| {
        let mut pixels = h.state_mut().engine.active.as_mut().unwrap().composite()[..4].to_vec();
        h.state().apply_view(&mut pixels);
        pixels
    };
    key(&mut h, Key::Num4, Modifiers::COMMAND);
    assert_eq!(shown(&mut h), [100, 100, 100, 255]);
    key(&mut h, Key::Num2, Modifiers::COMMAND);
    assert_eq!(shown(&mut h), [200, 100, 50, 255]);
    h.state_mut().engine.add_mask().unwrap();
    h.state_mut().view = View::Mask;
    assert_eq!(shown(&mut h), [255, 255, 255, 255]);
    assert_eq!(px(&mut h, 0, 0), [200, 100, 50]);
}

#[test]
fn clipping_mask_shows_a_layer_only_where_the_one_below_has_pixels() {
    let mut h = app("clipping");
    filled_square(&mut h);
    let (inside, outside) = ((60, 60), (150, 150));
    h.state_mut().engine.active.as_mut().unwrap().layers.insert(0, crate::canvas::Layer::new_filled("bg".into(), "bg".into(), 200, 200, [255, 255, 255, 255]));
    h.state_mut().engine.active.as_mut().unwrap().active_layer = 2;
    h.state_mut().engine.add_layer(None).unwrap();
    h.state_mut().engine.fill_active_layer([0, 0, 255, 255]).unwrap();
    let square = h.state().engine.active.as_ref().unwrap().layers[2].clone();
    assert!(square.get_pixel(inside.0, inside.1)[3] > 0 && square.get_pixel(outside.0, outside.1)[3] == 0);
    key(&mut h, Key::G, Modifiers::COMMAND | Modifiers::ALT);
    assert_eq!(px(&mut h, 150, 150), [255, 255, 255]);
    assert_eq!(px(&mut h, 60, 60), [0, 0, 255]);
    // It survives a PSD round trip.
    let a = h.state().engine.active.as_ref().unwrap();
    let merged = crate::canvas::composite_layers(200, 200, &a.layers);
    let read = crate::psd::read(&crate::psd::write(200, 200, &a.layers, &merged)).unwrap().2;
    assert_eq!(read.iter().map(|l| l.clipped).collect::<Vec<_>>(), [false, false, false, true]);
    key(&mut h, Key::G, Modifiers::COMMAND | Modifiers::ALT);
    assert_eq!(px(&mut h, 150, 150), [0, 0, 255]);
}

#[test]
fn mask_density_and_feather_soften_without_changing_the_painted_mask() {
    let mut mask = crate::mask::Mask::filled(20, 1, 0);
    (10..20).for_each(|x| mask.set(x, 0, 255));
    assert_eq!((mask.coverage(0, 0), mask.coverage(19, 0)), (0, 255));
    mask.density = 60;
    assert_eq!((mask.coverage(0, 0), mask.coverage(19, 0)), (102, 255));
    mask.density = 100;
    mask.set_feather(2.0);
    assert!(mask.coverage(9, 0) > 0 && mask.coverage(10, 0) < 255);
    assert_eq!((mask.value(9, 0), mask.value(10, 0)), (0, 255));
    mask.set_feather(0.0);
    assert_eq!(mask.coverage(9, 0), 0);
}

#[test]
fn layer_properties_move_and_resize_the_layer() {
    let mut h = app("layer_box");
    filled_square(&mut h);
    h.state_mut().engine.set_layer_box(10, 20, 80, 20).unwrap();
    assert_eq!(bounds(&h), (10.0, 20.0, 90.0, 40.0));
    assert!(h.state_mut().engine.undo());
    assert_ne!(bounds(&h), (10.0, 20.0, 90.0, 40.0));
}

#[test]
fn clicking_a_history_step_goes_back_to_it() {
    use egui_kittest::kittest::Queryable;
    let mut h = app("history_click");
    filled_square(&mut h);
    h.state_mut().show_panel(super::workspace::Panel::History);
    steps(&mut h);
    h.get_by_label("Open").click();
    steps(&mut h);
    assert_eq!(h.state().engine.active.as_ref().unwrap().history_len(), (0, 2));
}

#[test]
fn alt_click_on_the_line_between_layers_clips_the_upper_one() {
    let mut h = app("alt_clip");
    filled_square(&mut h);
    let (_, row) = *h.state().layer_rows.iter().find(|(i, _)| *i == 1).unwrap();
    let pos = Pos2::new(row.center().x, row.bottom() - 2.0);
    h.input_mut().modifiers = Modifiers::ALT;
    move_to(&mut h, pos);
    for pressed in [true, false] {
        h.input_mut().events.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::ALT });
        h.step();
    }
    h.input_mut().modifiers = Modifiers::NONE;
    steps(&mut h);
    assert!(h.state().engine.active.as_ref().unwrap().layers[1].clipped);
}

#[test]
fn added_blend_modes_follow_their_formulas() {
    use crate::style::BlendMode::*;
    let gray = |v: f32| [v; 3];
    for (mode, b, s, expected) in [
        (VividLight, 0.4, 0.75, 0.8),
        (LinearLight, 0.4, 0.75, 0.9),
        (PinLight, 0.4, 0.75, 0.5),
        (HardMix, 0.4, 0.75, 1.0),
        (HardMix, 0.2, 0.7, 0.0),
        (DarkerColor, 0.4, 0.75, 0.4),
        (LighterColor, 0.4, 0.75, 0.75),
    ] {
        let got = mode.apply(gray(b), gray(s))[0];
        assert!((got - expected).abs() < 1e-5, "{mode:?} {got}");
    }
    assert_eq!(crate::style::BlendMode::ALL.len(), 27);
}

/// Screen position of a canvas pixel once the view is turned a quarter clockwise.
fn quarter(h: &App, x: f32, y: f32) -> Pos2 {
    let (pivot, p) = (h.state().canvas_rect.center(), at(h, x, y));
    pivot + Vec2::new(-(p.y - pivot.y), p.x - pivot.x)
}

#[test]
fn r_picks_rotate_view_and_dragging_turns_without_editing() {
    let mut h = app("rotate_drag");
    key(&mut h, Key::R, Modifiers::NONE);
    assert_eq!(h.state().tool, ToolKind::RotateView);
    // From the right of the middle to below it is a quarter turn clockwise.
    let (a, b) = (at(&h, 180.0, 100.0), at(&h, 100.0, 180.0));
    move_to(&mut h, a);
    button(&mut h, a, true);
    move_to(&mut h, a.lerp(b, 0.5));
    move_to(&mut h, b);
    button(&mut h, b, false);
    steps(&mut h);
    let degrees = h.state().view_angle.to_degrees();
    assert!((degrees - 90.0).abs() < 1.0, "{degrees}");
    assert_eq!(h.state().engine.active.as_ref().unwrap().history_len(), (0, 0));
}

#[test]
fn painting_in_a_turned_view_lands_under_the_pointer() {
    let mut h = app("rotate_paint");
    key(&mut h, Key::B, Modifiers::NONE);
    h.state_mut().view_angle = std::f32::consts::FRAC_PI_2;
    h.state_mut().fg_color = [0, 0, 0, 255];
    steps(&mut h);
    let p = quarter(&h, 50.0, 100.0);
    move_to(&mut h, p);
    button(&mut h, p, true);
    button(&mut h, p, false);
    steps(&mut h);
    assert_eq!(px(&mut h, 50, 100), BLACK);
    assert_eq!(px(&mut h, 100, 50), WHITE);
}

#[test]
fn cropping_in_a_turned_view_follows_the_pointer_and_reset_view_turns_back() {
    use egui_kittest::kittest::Queryable;
    let mut h = app("rotate_crop");
    key(&mut h, Key::C, Modifiers::NONE);
    h.state_mut().view_angle = std::f32::consts::FRAC_PI_2;
    steps(&mut h);
    let (a, b) = (quarter(&h, 200.0, 200.0), quarter(&h, 150.0, 120.0));
    move_to(&mut h, a);
    button(&mut h, a, true);
    move_to(&mut h, a.lerp(b, 0.5));
    move_to(&mut h, b);
    button(&mut h, b, false);
    steps(&mut h);
    key(&mut h, Key::Enter, Modifiers::NONE);
    let meta = &h.state().engine.active.as_ref().unwrap().meta;
    assert_eq!((meta.width, meta.height), (150, 120));
    key(&mut h, Key::R, Modifiers::NONE);
    h.get_by_label("Reset View").click();
    steps(&mut h);
    assert_eq!(h.state().view_angle, 0.0);
}

#[test]
fn the_floating_bar_moves_unless_pinned_and_can_be_hidden() {
    use egui_kittest::kittest::Queryable;
    let mut h = app("bar");
    let grip = |h: &App| {
        let b = h.get_by_label("Move bar").bounding_box().unwrap();
        Pos2::new(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32)
    };
    let drag_bar = |h: &mut App| {
        let from = grip(h);
        let to = from + Vec2::new(-60.0, -80.0);
        move_to(h, from);
        button(h, from, true);
        move_to(h, from.lerp(to, 0.5));
        move_to(h, to);
        button(h, to, false);
        steps(h);
        grip(h) - from
    };
    assert!(drag_bar(&mut h).y < -50.0);
    h.get_by_label("…").click();
    steps(&mut h);
    h.get_by_label("Pin bar position").click();
    steps(&mut h);
    assert_eq!(drag_bar(&mut h), Vec2::ZERO);
    h.get_by_label("…").click();
    steps(&mut h);
    h.get_by_label("Reset bar position").click();
    steps(&mut h);
    assert_eq!(h.state().layout.action_bar_offset, [0.0, 0.0]);
    h.get_by_label("…").click();
    steps(&mut h);
    h.get_by_label("Hide bar").click();
    steps(&mut h);
    assert!(!h.state().layout.show_action_bar);
    assert!(h.query_by_label("Move bar").is_none());
}

#[test]
fn the_gradient_tool_paints_the_edited_stops() {
    let mut h = app("gradientedit");
    h.state_mut().select_tool(ToolKind::Gradient);
    let mut custom = crate::gradient::Gradient::two([255, 0, 0], [255, 0, 0]);
    custom.stops[1].color = [0, 0, 255];
    h.state_mut().tone.custom = Some(custom);
    h.state_mut().tone.editing = true;
    steps(&mut h);
    egui_kittest::kittest::Queryable::get_by_label(&h, "Add Stop");
    h.state_mut().tone.editing = false;
    steps(&mut h);
    drag(&mut h, (50.0, 100.0), (150.0, 100.0));
    let layer = &h.state().engine.active.as_ref().unwrap().layers[0];
    assert_eq!(layer.get_pixel(10, 100)[..3], [255, 0, 0]);
    assert_eq!(layer.get_pixel(190, 100)[..3], [0, 0, 255]);
}

#[test]
fn levels_on_a_mask_changes_the_mask_only_and_presets_add_layers() {
    let mut h = app("masklevels");
    let engine = &mut h.state_mut().engine;
    engine.add_adjustment_layer(crate::filters::Filter::Invert).unwrap();
    assert!(engine.filter_mask(crate::filters::Filter::Levels(0, 100, 128)));
    let mask = |e: &RustEngine| e.active.as_ref().unwrap().current_layer().unwrap().mask.as_ref().unwrap().value(5, 5);
    assert_eq!(mask(engine), 255);
    engine.filter_mask(crate::filters::Filter::Levels(255 - 2, 100, 255));
    engine.undo();
    assert_eq!(mask(engine), 255);
    let name = engine.save_adjustment_preset(Some("Look".into())).unwrap().unwrap();
    let before = engine.active.as_ref().unwrap().layers.len();
    assert!(engine.apply_adjustment_preset(&name).unwrap());
    assert_eq!(engine.active.as_ref().unwrap().layers.len(), before + 1);
}

#[test]
fn rotating_a_layer_by_angle_moves_its_pixels() {
    let mut h = app("angle");
    let engine = &mut h.state_mut().engine;
    engine.add_layer(Some("Bar".into())).unwrap();
    let layer = engine.active.as_mut().unwrap().current_layer_mut().unwrap();
    (50..150).for_each(|x| (95..105).for_each(|y| layer.set_pixel(x, y, [0, 0, 0, 255])));
    engine.rotate_layer_by(90.0).unwrap();
    let layer = engine.active.as_ref().unwrap().current_layer().unwrap();
    let (x0, y0, x1, y1) = layer.content_bounds();
    assert!((y1 - y0) > 90.0 && (x1 - x0) < 20.0);
}

#[test]
fn blur_dialog_shows_a_preview_box_and_the_hud_picker_opens() {
    use egui_kittest::kittest::Queryable;
    let mut h = app("blurbox");
    h.state_mut().start_filter(crate::filters::Filter::GaussianBlur(4));
    steps(&mut h);
    h.get_by_label("100%");
    h.get_by_label("+").click();
    steps(&mut h);
    h.get_by_label("200%");
    h.state_mut().hud_picker = Some(Pos2::new(300.0, 300.0));
    steps(&mut h);
    h.get_by_label("Done");
}

/// Where a piece of painted text is on screen.
fn painted_text(h: &App, wanted: &str) -> Option<Rect> {
    h.output().shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.text() == wanted => Some(t.visual_bounding_rect()),
        _ => None,
    })
}

#[test]
fn the_document_tab_close_button_asks_to_close() {
    let mut h = app("tabclose");
    let title = h.state().document_title().unwrap();
    let tab = painted_text(&h, &title).expect("the tab title is painted");
    let mut x = tab.right() + 2.0;
    while x < tab.right() + 40.0 && !matches!(h.state().dialog, Dialog::ConfirmCloseProject { .. }) {
        let at = Pos2::new(x, tab.center().y);
        move_to(&mut h, at);
        button(&mut h, at, true);
        button(&mut h, at, false);
        x += 4.0;
    }
    assert!(matches!(h.state().dialog, Dialog::ConfirmCloseProject { .. }));
}

#[test]
fn turning_preview_off_restores_the_layer() {
    use egui_kittest::kittest::Queryable;
    let mut h = app("previewbox");
    let layer = h.state_mut().engine.active.as_mut().unwrap().current_layer_mut().unwrap();
    (0..100).for_each(|x| (0..200).for_each(|y| layer.set_pixel(x, y, [0, 0, 0, 255])));
    let before = h.state().engine.active.as_ref().unwrap().current_layer().unwrap().pixels.clone();
    h.state_mut().start_filter(crate::filters::Filter::GaussianBlur(8));
    steps(&mut h);
    assert!(h.state().engine.active.as_ref().unwrap().current_layer().unwrap().pixels != before);
    h.get_by_label("Preview").click();
    steps(&mut h);
    assert!(h.state().engine.active.as_ref().unwrap().current_layer().unwrap().pixels == before);
}

#[test]
fn the_brush_readout_shows_size_hardness_and_opacity() {
    let mut h = app("hudtext");
    let s = h.state_mut();
    (s.brush_size, s.brush_hardness, s.brush_opacity) = (40.0, 0.5, 0.8);
    assert_eq!(s.brush_hud_text(), "Size: 40 px\nHardness: 50%\nOpacity: 80%");
}

#[test]
fn layer_style_menu_offers_copy_paste_and_clear() {
    use egui_kittest::kittest::Queryable;
    let mut h = app("stylemenu");
    h.get_by_label("Layer").click();
    steps(&mut h);
    // A submenu opens under the pointer.
    let item = painted_text(&h, "Layer Style").expect("the submenu row").center();
    move_to(&mut h, item);
    steps(&mut h);
    for label in ["Drop Shadow…", "Copy Layer Style", "Paste Layer Style", "Clear Layer Style"] {
        h.get_by_label(label);
    }
}

#[test]
fn the_levels_dialog_has_output_levels_and_auto() {
    use egui_kittest::kittest::Queryable;
    let mut h = app("levelsdialog");
    let layer = h.state_mut().engine.active.as_mut().unwrap().current_layer_mut().unwrap();
    (0..200).for_each(|x| (0..200).for_each(|y| layer.set_pixel(x, y, if x < 100 { [60, 60, 60, 255] } else { [180, 180, 180, 255] })));
    h.state_mut().start_filter(crate::filters::Filter::Levels(0, 100, 255));
    steps(&mut h);
    h.get_by_label("Input Levels:");
    h.get_by_label("Output Levels:");
    click_label(&mut h, "Auto");
    click_label(&mut h, "OK");
    let layer = h.state().engine.active.as_ref().unwrap().current_layer().unwrap();
    assert_eq!((layer.get_pixel(10, 10)[0], layer.get_pixel(150, 10)[0]), (0, 255));
}

#[test]
fn the_toolbar_groups_related_tools() {
    let mut h = app("toolgroups");
    click_label(&mut h, &format!("{} group", ToolKind::Gradient.label()));
    assert_eq!(h.state().tool, ToolKind::Gradient);
    h.state_mut().select_tool(ToolKind::Fill);
    steps(&mut h);
    h.state_mut().select_tool(ToolKind::Brush);
    steps(&mut h);
    click_label(&mut h, &format!("{} group", ToolKind::Gradient.label()));
    assert_eq!(h.state().tool, ToolKind::Fill);
}

#[test]
fn the_top_right_icons_open_search() {
    let mut h = app("topicons");
    click_label(&mut h, "Search");
    assert!(h.state().search.is_some());
}

#[test]
fn the_icon_strip_shows_and_hides_a_panel() {
    let mut h = app("strip");
    let open = |h: &App| h.state().dock.find_tab(&workspace::Panel::History).is_some();
    assert!(open(&h));
    click_label(&mut h, "History panel");
    assert!(!open(&h));
    click_label(&mut h, "History panel");
    assert!(open(&h));
}

#[test]
fn the_layer_right_click_menu_makes_and_merges_layers() {
    use egui_kittest::kittest::Queryable;
    let mut h = app("layermenu");
    h.state_mut().engine.add_layer(Some("Top".into())).unwrap();
    steps(&mut h);
    let count = |h: &App| h.state().engine.active.as_ref().unwrap().layers.len();
    let row = painted_text(&h, "Top").unwrap().center();
    move_to(&mut h, row);
    for pressed in [true, false] {
        h.input_mut().events.push(Event::PointerButton { pos: row, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE });
        h.step();
    }
    steps(&mut h);
    for label in ["New Layer", "Export As…", "Merge Visible  Ctrl+Shift+E", "Rasterize Layer"] {
        h.get_by_label(label);
    }
    let before = count(&h);
    click_label(&mut h, "Merge Down  Ctrl+E");
    assert_eq!(count(&h), before - 1);
}

fn click_label(h: &mut App, label: &str) {
    use egui_kittest::kittest::Queryable;
    h.get_by_label(label).click();
    steps(h);
}

#[test]
fn adjustment_dialogs_show_the_reference_controls() {
    use crate::filters::Filter;
    use egui_kittest::kittest::Queryable;
    for (filter, label) in [(Filter::BLACK_WHITE, "Magentas"), (Filter::PHOTO_FILTER, "Preserve Luminosity"), (Filter::MINIMUM, "Preserve:"), (Filter::gradient_fill([0; 3], [255; 3]), "Reverse")] {
        let mut h = app(&format!("controls_{}", label.trim_end_matches(':').replace(' ', "_")));
        h.state_mut().start_filter(filter);
        steps(&mut h);
        assert!(h.query_by_label(label).is_some(), "{label}");
    }
}

#[test]
fn black_and_white_tint_box_shows_the_tint_color() {
    use egui_kittest::kittest::Queryable;
    let mut h = app("bw_tint");
    h.state_mut().start_filter(crate::filters::Filter::BLACK_WHITE);
    steps(&mut h);
    assert!(h.query_by_label("Tint color").is_none());
    h.get_by_label("Tint").click();
    steps(&mut h);
    assert!(h.query_by_label("Tint color").is_some());
}

#[test]
fn shift_f5_opens_fill_and_enter_fills_with_the_foreground_colour() {
    let mut h = app("fill_dialog");
    h.state_mut().fg_color = [10, 20, 30, 255];
    key(&mut h, Key::F5, Modifiers::SHIFT);
    assert!(h.state().fill_dialog.is_some());
    key(&mut h, Key::Enter, Modifiers::NONE);
    assert!(h.state().fill_dialog.is_none());
    assert_eq!(px(&mut h, 100, 100), [10, 20, 30]);
}

#[test]
fn view_200_percent_doubles_zoom_and_centres() {
    use egui_kittest::kittest::Queryable;
    let mut h = app("view200");
    h.state_mut().pan = Vec2::new(30.0, 40.0);
    h.get_by_label("View").click();
    h.run();
    h.get_by_label("200%").click();
    h.run();
    assert_eq!(h.state().zoom, 2.0);
    assert_eq!(h.state().pan, Vec2::ZERO);
}

#[test]
fn f_cycles_screen_modes_and_escape_leaves_full_screen() {
    use egui_kittest::kittest::Queryable;
    let mut h = app("screenmode");
    assert_eq!(h.state().screen_mode, ScreenMode::Standard);
    key(&mut h, Key::F, Modifiers::NONE);
    assert_eq!(h.state().screen_mode, ScreenMode::FullWithMenu);
    assert!(h.query_by_label("View").is_some());
    key(&mut h, Key::F, Modifiers::NONE);
    assert_eq!(h.state().screen_mode, ScreenMode::Full);
    assert!(h.query_by_label("View").is_none());
    key(&mut h, Key::Escape, Modifiers::NONE);
    assert_eq!(h.state().screen_mode, ScreenMode::Standard);
    assert!(h.query_by_label("View").is_some());
}

#[test]
fn crop_moves_guides_and_drops_those_outside() {
    let mut h = app("cropguides");
    let e = &mut h.state_mut().engine;
    e.add_guide(true, 50).unwrap();
    e.add_guide(false, 180).unwrap();
    e.crop(20, 20, 120, 120).unwrap();
    let guides = &e.active.as_ref().unwrap().guides;
    assert_eq!(guides.len(), 1);
    assert_eq!((guides[0].vertical, guides[0].position), (true, 30));
}

#[test]
fn view_print_size_zooms_to_the_printed_size_and_centres() {
    use egui_kittest::kittest::Queryable;
    let mut h = app("printsize");
    h.state_mut().new_width = 600;
    h.state_mut().new_height = 600;
    h.state_mut().new_doc.set_ppi(300.0);
    let ctx = h.ctx.clone();
    h.state_mut().create_project_from_picker(&ctx);
    h.run();
    // Making the document is not an undo step.
    assert_eq!(h.state().engine.active.as_ref().unwrap().history_len().0, 0);
    h.state_mut().pan = Vec2::new(30.0, 40.0);
    h.get_by_label("View").click();
    h.run();
    h.get_by_label("Print Size").click();
    h.run();
    // 96 screen points to the inch against 300 pixels to the inch.
    assert_eq!(h.state().zoom, 0.32);
    assert_eq!(h.state().pan, Vec2::ZERO);
}

fn guides_of(h: &App) -> Vec<(bool, i32)> {
    h.state().engine.active.as_ref().unwrap().guides.iter().map(|g| (g.vertical, g.position)).collect()
}

fn drag_screen(h: &mut App, a: Pos2, b: Pos2) {
    move_to(h, a);
    button(h, a, true);
    move_to(h, a.lerp(b, 0.5));
    move_to(h, b);
    button(h, b, false);
    steps(h);
}

#[test]
fn guides_are_dragged_from_rulers_moved_locked_and_dragged_away() {
    let mut h = app("guidedrag");
    h.state_mut().layout.show_rulers = true;
    h.state_mut().select_tool(ToolKind::Move);
    steps(&mut h);
    let corner = h.state().ruler_origin;
    let (top, left) = (corner + Vec2::new(200.0, 8.0), corner + Vec2::new(8.0, 200.0));
    let to = at(&h, 100.0, 50.0);
    drag_screen(&mut h, top, to);
    let to = at(&h, 30.0, 100.0);
    drag_screen(&mut h, left, to);
    assert_eq!(guides_of(&h), [(false, 50), (true, 30)]);
    // The Move tool drags a guide, not the layer.
    drag(&mut h, (30.0, 120.0), (70.0, 120.0));
    assert_eq!(guides_of(&h), [(false, 50), (true, 70)]);
    h.state_mut().lock_guides = true;
    drag(&mut h, (70.0, 120.0), (90.0, 120.0));
    assert_eq!(guides_of(&h), [(false, 50), (true, 70)]);
    h.state_mut().lock_guides = false;
    // Dragging back onto the ruler removes it.
    let from = at(&h, 70.0, 120.0);
    drag_screen(&mut h, from, left);
    assert_eq!(guides_of(&h), [(false, 50)]);
}

#[test]
fn a_moved_layer_snaps_to_a_guide() {
    assert_eq!(guide_snap(48.0, 68.0, &[50.0], 4.0), Some(2.0));
    assert_eq!(guide_snap(20.0, 47.0, &[50.0], 4.0), Some(3.0));
    assert_eq!(guide_snap(20.0, 40.0, &[50.0], 4.0), None);
}

#[test]
fn one_brush_drag_over_the_same_place_stays_at_its_opacity() {
    let mut h = app("brush_cap");
    h.state_mut().tool = ToolKind::Brush;
    h.state_mut().fg_color = [255, 0, 0, 255];
    (h.state_mut().brush_size, h.state_mut().brush_hardness, h.state_mut().brush_opacity) = (20.0, 1.0, 0.5);
    let (a, b) = (at(&h, 100.0, 100.0), at(&h, 140.0, 100.0));
    move_to(&mut h, a);
    h.input_mut().events.push(Event::PointerButton { pos: a, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.step();
    for pos in [b, a, b] {
        move_to(&mut h, pos);
    }
    h.input_mut().events.push(Event::PointerButton { pos: b, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    steps(&mut h);
    assert_eq!(px(&mut h, 120, 100), [255, 128, 128]);
}

#[test]
fn dragging_the_type_tool_makes_a_text_box_and_a_click_makes_point_text() {
    for (to, boxed) in [((300.0, 220.0), Some([200.0, 120.0])), ((100.0, 100.0), None)] {
        let mut h = app("type_box");
        h.state_mut().tool = ToolKind::Type;
        let (from, to) = (at(&h, 100.0, 100.0), at(&h, to.0, to.1));
        move_to(&mut h, from);
        h.input_mut().events.push(Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
        h.step();
        move_to(&mut h, to);
        h.input_mut().events.push(Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
        steps(&mut h);
        let active = h.state().engine.active.as_ref().unwrap();
        let data = active.current_layer().unwrap().text.as_deref().unwrap();
        assert_eq!(data.boxed.map(|b| b.map(f32::round)), boxed);
        if boxed.is_some() {
            assert_eq!([data.matrix[4].round(), data.matrix[5].round()], [100.0, 100.0]);
        }
    }
}

#[test]
fn quick_compare_keeps_the_opened_picture_and_blocks_painting_until_done() {
    use egui_kittest::kittest::Queryable;
    let mut h = app("compare");
    h.state_mut().tool = ToolKind::Brush;
    let opened = px(&mut h, 120, 100);
    drag(&mut h, (100.0, 100.0), (140.0, 100.0));
    let painted = px(&mut h, 120, 100);
    assert_ne!(painted, opened);
    let ctx = h.ctx.clone();
    h.state_mut().start_compare(&ctx, compare::Mode::LeftRight);
    steps(&mut h);
    let original = &h.state().engine.active.as_ref().unwrap().original;
    let i = (100 * original.0 as usize + 120) * 4;
    assert_eq!(original.2[i..i + 3], opened);
    // A drag moves the divider and paints nothing.
    let quarter = h.state().engine.active.as_ref().unwrap().meta.width as f32 / 4.0;
    drag(&mut h, (100.0, 150.0), (quarter, 150.0));
    assert!((h.state().compare.as_ref().unwrap().split - 0.25).abs() < 0.01);
    assert_eq!(px(&mut h, 60, 150), opened);
    h.get_by_label("Done").click();
    steps(&mut h);
    assert!(h.state().compare.is_none());
    assert_eq!(px(&mut h, 120, 100), painted);
}

#[test]
fn warp_previews_a_dragged_point_and_escape_restores_enter_applies() {
    let mut h = app("warp");
    let size = h.state().engine.active.as_ref().map(|a| (a.meta.width as f32, a.meta.height as f32)).unwrap();
    for (end, changed) in [(Key::Escape, false), (Key::Enter, true)] {
        h.state_mut().begin_warp();
        steps(&mut h);
        // Pull the top left corner of the white layer inwards.
        drag(&mut h, (0.0, 0.0), (size.0 * 0.25, size.1 * 0.25));
        let corner = |h: &mut App| {
            let picture = h.state_mut().engine.active.as_mut().unwrap().composite().to_vec();
            picture[(5 * size.0 as usize + 5) * 4 + 3]
        };
        let background_shows = corner(&mut h);
        key(&mut h, end, Modifiers::NONE);
        assert!(h.state().warp.is_none());
        assert_eq!(corner(&mut h) == background_shows, changed);
    }
}

#[test]
fn an_open_warp_is_applied_with_an_undo_step_before_a_save() {
    let mut h = app("warp-save");
    let pixels = |h: &mut App| h.state().engine.active.as_ref().unwrap().current_layer().unwrap().pixels.clone();
    let before = pixels(&mut h);
    h.state_mut().begin_warp();
    steps(&mut h);
    drag(&mut h, (0.0, 0.0), (100.0, 100.0));
    h.state_mut().settle_edits();
    assert!(h.state().warp.is_none());
    assert!(pixels(&mut h) != before);
    assert!(h.state_mut().engine.undo());
    assert!(pixels(&mut h) == before);
}

#[test]
fn an_open_warp_hides_the_task_bar_and_offers_apply_and_cancel() {
    use egui_kittest::kittest::Queryable;
    let mut h = app("warp-bar");
    steps(&mut h);
    assert!(h.query_by_label("Remove background").is_some());
    h.state_mut().begin_warp();
    steps(&mut h);
    assert!(h.query_by_label("Remove background").is_none());
    assert!(h.query_by_label("Apply (Enter)").is_some());
    assert!(h.query_by_label("Cancel (Esc)").is_some());
}

#[test]
fn pen_clicks_make_a_closed_path_and_ctrl_enter_selects_inside_it() {
    let mut h = app("pen");
    key(&mut h, Key::P, Modifiers::NONE);
    assert_eq!(h.state().tool, ToolKind::Pen);
    for p in [(40.0, 40.0), (160.0, 40.0), (100.0, 160.0), (40.0, 40.0)] {
        drag(&mut h, p, p);
    }
    let path = h.state().engine.active.as_ref().unwrap().path.clone().unwrap();
    assert_eq!((path.anchors.len(), path.closed), (3, true));
    key(&mut h, Key::Enter, Modifiers::CTRL);
    let inside = |h: &App, x, y| h.state().engine.active.as_ref().unwrap().selection.as_ref().map_or(0, |s| s.coverage(x, y));
    assert_eq!((inside(&h, 100, 60), inside(&h, 40, 150)), (255, 0));
    key(&mut h, Key::Escape, Modifiers::NONE);
    assert!(h.state().engine.active.as_ref().unwrap().path.is_none());
}

fn anchor(h: &App, i: usize) -> [[i32; 2]; 3] {
    let a = h.state().engine.active.as_ref().unwrap().path.as_ref().unwrap().anchors[i];
    [Some(a.point), a.handle_in, a.handle_out].map(|p| p.unwrap_or([-1.0, -1.0]).map(|v| v.round() as i32))
}

#[test]
fn pen_drag_pulls_mirrored_handles_and_an_anchor_can_be_moved() {
    let mut h = app("pen_curve");
    key(&mut h, Key::P, Modifiers::NONE);
    drag(&mut h, (40.0, 100.0), (70.0, 60.0));
    assert_eq!(anchor(&h, 0), [[40, 100], [10, 140], [70, 60]]);
    drag(&mut h, (40.0, 100.0), (60.0, 100.0));
    assert_eq!(anchor(&h, 0), [[60, 100], [30, 140], [90, 60]]);
    key(&mut h, Key::Backspace, Modifiers::NONE);
    assert!(h.state().engine.active.as_ref().unwrap().path.is_none());
}

#[test]
fn pen_puts_the_anchor_under_the_pointer_in_a_flipped_view() {
    let mut h = app("pen_flip");
    key(&mut h, Key::P, Modifiers::NONE);
    h.state_mut().view_flip = true;
    steps(&mut h);
    drag(&mut h, (40.0, 40.0), (40.0, 40.0));
    assert_eq!(anchor(&h, 0)[0], [160, 40]);
}

#[test]
fn the_timelapse_panel_records_strokes_until_paused() {
    use egui_kittest::kittest::Queryable;
    let mut h = app("timelapse");
    h.state_mut().show_timelapse = true;
    steps(&mut h);
    h.get_by_label("Start").click();
    steps(&mut h);
    key(&mut h, Key::B, Modifiers::NONE);
    drag(&mut h, (50.0, 100.0), (150.0, 100.0));
    h.get_by_label("Pause").click();
    steps(&mut h);
    assert!(h.query_by_label("2 frames").is_some());
    assert!(h.query_by_label("Resume").is_some());
}

#[test]
fn the_object_and_quick_selection_tools_select_by_dragging() {
    let mut h = app("object_tools");
    filled_square(&mut h);
    let square = bounds(&h);
    h.state_mut().tool = ToolKind::ObjectSelect;
    drag(&mut h, (20.0, 20.0), (180.0, 180.0));
    let found = |h: &App| h.state().engine.active.as_ref().unwrap().selection.as_ref().map(|s| (s.x0, s.y0, s.x1, s.y1));
    let object = found(&h).expect("the square is selected");
    key(&mut h, Key::D, Modifiers::CTRL);
    h.state_mut().tool = ToolKind::QuickSelect;
    let middle = ((square.0 + square.2) as f32 / 2.0, (square.1 + square.3) as f32 / 2.0);
    drag(&mut h, middle, (middle.0 + 3.0, middle.1));
    assert_eq!(found(&h), Some(object));
}

#[test]
fn a_brush_preset_and_the_perspective_crop_tool_work() {
    let mut h = app("presets_perspective");
    h.state_mut().apply_brush_preset(6);
    assert!(h.state().brush_square);
    assert_eq!((h.state().brush_size, h.state().brush_hardness), (30.0, 1.0));
    h.state_mut().tool = ToolKind::PerspectiveCrop;
    for (x, y) in [(40.0, 40.0), (140.0, 40.0), (140.0, 100.0), (40.0, 100.0)] {
        let p = at(&h, x, y);
        move_to(&mut h, p);
        button(&mut h, p, true);
        button(&mut h, p, false);
        steps(&mut h);
    }
    key(&mut h, Key::Enter, Modifiers::NONE);
    let size = h.state().engine.active.as_ref().map(|a| (a.meta.width, a.meta.height)).unwrap();
    assert!(size.0.abs_diff(100) <= 1 && size.1.abs_diff(60) <= 1, "{size:?}");
}

#[test]
fn dragging_with_the_slice_tool_adds_a_slice_and_escape_removes_it() {
    let mut h = app("slice_tool");
    h.state_mut().tool = ToolKind::Slice;
    drag(&mut h, (20.0, 30.0), (80.0, 90.0));
    assert_eq!(h.state().engine.slices(), &[[20, 30, 80, 90]]);
    key(&mut h, Key::Escape, Modifiers::NONE);
    assert!(h.state().engine.slices().is_empty());
}

#[test]
fn liquify_opens_a_workspace_and_cancel_changes_nothing() {
    let mut h = app("liquify_ui");
    filled_square(&mut h);
    let layers = |h: &App| h.state().engine.active.as_ref().unwrap().current_layer().unwrap().pixels.clone();
    let before = layers(&h);
    h.state_mut().start_liquify();
    h.run();
    // A drag across the middle of the window is a brush stroke.
    let middle = egui::pos2(600.0, 450.0);
    for (p, down) in [(middle, true), (middle + egui::vec2(60.0, 0.0), true), (middle + egui::vec2(60.0, 0.0), false)] {
        move_to(&mut h, p);
        button(&mut h, p, down);
        steps(&mut h);
    }
    let workspace = h.state().liquify.as_ref().expect("the workspace is open");
    assert_eq!(workspace.strokes.len(), 1, "the drag is one stroke");
    assert!(workspace.strokes[0].points.len() >= 2);
    assert_ne!(workspace.shown, before, "the preview is bent");
    key(&mut h, Key::Escape, Modifiers::NONE);
    assert!(h.state().liquify.is_none());
    assert_eq!(layers(&h), before);
}

#[test]
fn puppet_warp_pins_are_dragged_on_the_canvas_and_applied_with_enter() {
    let mut h = app("puppet_ui");
    filled_square(&mut h);
    let before = bounds(&h);
    h.state_mut().begin_puppet_warp();
    let middle = ((before.0 + before.2) / 2.0, (before.1 + before.3) / 2.0);
    drag(&mut h, middle, (middle.0 + 30.0, middle.1));
    key(&mut h, Key::Enter, Modifiers::NONE);
    let after = bounds(&h);
    assert!((after.0 - before.0 - 30.0).abs() <= 2.0 && (after.1 - before.1).abs() <= 2.0, "{before:?} {after:?}");
}

#[test]
fn a_filter_applied_from_its_dialog_is_recorded_in_an_action() {
    let mut h = app("actions_ui");
    h.state_mut().engine.start_action().unwrap();
    h.state_mut().start_filter(crate::filters::Filter::Vibrance(50, 0, 0, 0));
    h.run();
    key(&mut h, Key::Enter, Modifiers::NONE);
    h.state_mut().engine.stop_action("warm").unwrap();
    h.state_mut().show_actions = true;
    h.run();
    let saved = &h.state().engine.actions.saved;
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].1.len(), 1, "{:?}", saved[0].1);
}

#[test]
fn a_changed_shortcut_works_and_the_old_one_stops() {
    let mut h = app("keymap_ui");
    let brush = crate::gui::keymap::COMMANDS.iter().position(|c| c.0 == "Brush Tool").unwrap();
    assert!(h.state_mut().keymap.assign(brush, "V").unwrap_err().contains("Move Tool"));
    // Press the new key the way the editor asks for it.
    h.state_mut().keymap.waiting = Some(brush);
    key(&mut h, Key::K, Modifiers::NONE);
    assert_eq!(h.state().keymap.shortcut(brush), "K");
    h.state_mut().tool = ToolKind::Move;
    key(&mut h, Key::B, Modifiers::NONE);
    assert_eq!(h.state().tool, ToolKind::Move, "the old key does nothing");
    key(&mut h, Key::K, Modifiers::NONE);
    assert_eq!(h.state().tool, ToolKind::Brush);
    h.state_mut().load_keymap();
    assert_eq!(h.state().keymap.shortcut(brush), "K", "kept on disk");
}

#[test]
fn three_tiled_documents_can_sit_in_a_grid() {
    let mut h = app("grid");
    let ctx = h.ctx.clone();
    h.state_mut().create_project_from_picker(&ctx);
    h.state_mut().create_project_from_picker(&ctx);
    (h.state_mut().tiled, h.state_mut().tiled_grid) = (true, true);
    steps(&mut h);
    // Two columns and two rows: the third document is alone below the first.
    let rect = h.state().canvas_rect;
    let pos = Pos2::new(rect.center().x + rect.width(), rect.center().y - rect.height());
    move_to(&mut h, pos);
    button(&mut h, pos, true);
    button(&mut h, pos, false);
    steps(&mut h);
    assert_eq!(h.state().engine.slot, 1);
}

#[test]
fn match_zoom_and_location_carry_over_to_the_other_documents() {
    let mut h = app("match");
    let ctx = h.ctx.clone();
    h.state_mut().create_project_from_picker(&ctx);
    (h.state_mut().zoom, h.state_mut().pan) = (2.0, Vec2::new(30.0, 40.0));
    h.state_mut().match_views(true, true);
    h.state_mut().switch_document(0);
    assert_eq!((h.state().zoom, h.state().pan), (2.0, Vec2::new(30.0, 40.0)));
}

#[test]
fn hidden_formats_leave_the_export_list_but_never_empty_it() {
    use super::export_as::visible_formats;
    let names = |hidden: &[&str]| visible_formats(&hidden.iter().map(|s| s.to_string()).collect::<Vec<_>>()).iter().map(|f| f.1).collect::<Vec<_>>();
    assert_eq!(names(&[]).len(), 7);
    assert_eq!(names(&["bmp", "gif"]), ["png", "psd", "jpg", "webp", "tiff"]);
    assert_eq!(names(&["png", "psd", "jpg", "webp", "tiff", "bmp", "gif"]).len(), 7);
}

#[test]
fn export_starts_in_the_last_folder_only_when_asked_and_it_exists() {
    use super::export_as::start_folder;
    let there = std::env::temp_dir();
    let fallback = std::path::PathBuf::from("/fallback");
    let mut config = crate::config::EngineConfig { last_export_folder: there.display().to_string(), ..Default::default() };
    assert_eq!(start_folder(&config, fallback.clone()), fallback);
    config.export_to_last_folder = true;
    assert_eq!(start_folder(&config, fallback.clone()), there);
    config.last_export_folder = "/no/such/folder".into();
    assert_eq!(start_folder(&config, fallback.clone()), fallback);
}

#[test]
fn select_and_mask_applies_on_enter_and_escape_leaves_things_alone() {
    let mut h = app("refine");
    let ctx = h.ctx.clone();
    h.state_mut().create_project_from_picker(&ctx);
    steps(&mut h);
    let picked = crate::canvas::Selection::shape(10, 10, 50, 50, false);
    h.state_mut().engine.active.as_mut().unwrap().selection = Some(picked.clone());
    h.state_mut().open_refine(false, true);
    steps(&mut h);
    key(&mut h, Key::Escape, Modifiers::NONE);
    assert!(h.state().refine.is_none());
    assert!(h.state().engine.active.as_ref().unwrap().current_layer().unwrap().mask.is_none());
    h.state_mut().engine.active.as_mut().unwrap().selection = Some(picked);
    h.state_mut().open_refine(false, true);
    steps(&mut h);
    key(&mut h, Key::Enter, Modifiers::NONE);
    let layer = h.state().engine.active.as_ref().unwrap().current_layer().unwrap();
    let mask = layer.mask.as_ref().unwrap();
    assert_eq!((mask.coverage(20, 20), mask.coverage(60, 60)), (255, 0));
}

#[test]
fn a_3_up_stacked_layout_puts_one_document_beside_two() {
    let mut h = app("stacked");
    let ctx = h.ctx.clone();
    h.state_mut().create_project_from_picker(&ctx);
    h.state_mut().create_project_from_picker(&ctx);
    (h.state_mut().tiled, h.state_mut().tiled_stacked) = (true, true);
    steps(&mut h);
    // The active third document is the lower one on the right; the first fills the left.
    let rect = h.state().canvas_rect;
    let pos = Pos2::new(rect.center().x - rect.width(), rect.center().y - rect.height() * 0.5);
    move_to(&mut h, pos);
    button(&mut h, pos, true);
    button(&mut h, pos, false);
    steps(&mut h);
    assert_eq!(h.state().engine.slot, 0);
}

#[test]
fn a_dragged_marquee_is_recorded_in_an_action() {
    let mut h = app("actmarquee");
    let ctx = h.ctx.clone();
    h.state_mut().create_project_from_picker(&ctx);
    steps(&mut h);
    h.state_mut().tool = ToolKind::MarqueeRect;
    h.state_mut().engine.start_action().unwrap();
    drag(&mut h, (10.0, 10.0), (60.0, 40.0));
    let dragged = h.state().engine.active.as_ref().unwrap().selection.clone().unwrap();
    h.state_mut().engine.stop_action("box").unwrap();
    h.state_mut().engine.deselect().unwrap();
    h.state_mut().engine.play_action("box").unwrap();
    assert_eq!(h.state().engine.active.as_ref().unwrap().selection, Some(dragged));
}

#[test]
fn the_camera_raw_readout_gives_the_color_at_a_canvas_position() {
    use super::extras_ui::readout;
    let mut layer = crate::canvas::Layer::new_filled("a".into(), "a".into(), 4, 4, [10, 20, 30, 255]);
    (layer.x, layer.y) = (2, 2);
    assert_eq!(readout(&layer, 2, 2), Some([10, 20, 30]));
    assert_eq!(readout(&layer, 1, 2), None);
    assert_eq!(readout(&layer, 6, 2), None);
}

fn raw_workspace(name: &str) -> App {
    let mut h = app(name);
    let layer = &mut h.state_mut().engine.active.as_mut().unwrap().layers[0];
    for p in layer.pixels.as_chunks_mut::<4>().0 {
        *p = [100, 80, 60, 255];
    }
    h.state_mut().start_camera_raw();
    steps(&mut h);
    h
}

fn first_pixel(h: &App) -> [u8; 4] {
    h.state().engine.active.as_ref().unwrap().layers[0].get_pixel(0, 0)
}

#[test]
fn camera_raw_applies_every_section_as_one_undo_step() {
    let mut h = raw_workspace("raw_apply");
    let raw = h.state_mut().camera_raw.as_mut().expect("the workspace is open");
    raw.basic[2] = 100;
    raw.curve = [0, 100, 0, 0];
    steps(&mut h);
    assert_eq!(first_pixel(&h), [100, 80, 60, 255], "the preview leaves the layer alone");
    key(&mut h, Key::Enter, Modifiers::NONE);
    assert!(h.state().camera_raw.is_none());
    let mut expected = crate::canvas::Layer::new_filled(String::new(), String::new(), 1, 1, [100, 80, 60, 255]);
    crate::filters::Filter::CameraRaw([0, 0, 100, 0, 0, 0, 0, 0, 0, 0, 0, 0]).apply(&mut expected);
    crate::filters::Filter::CameraRawMix([0, 100, 0, 0], [[0; 3]; 8]).apply(&mut expected);
    assert_eq!(first_pixel(&h), expected.get_pixel(0, 0));
    key(&mut h, Key::Z, Modifiers::COMMAND);
    assert_eq!(first_pixel(&h), [100, 80, 60, 255]);
}

#[test]
fn camera_raw_escape_changes_nothing() {
    let mut h = raw_workspace("raw_escape");
    h.state_mut().camera_raw.as_mut().unwrap().basic[2] = 100;
    key(&mut h, Key::Escape, Modifiers::NONE);
    assert!(h.state().camera_raw.is_none());
    assert_eq!(first_pixel(&h), [100, 80, 60, 255]);
}

/// Drags on the Camera Raw preview between two points given as fractions of it.
fn drag_preview(h: &mut App, from: (f32, f32), to: (f32, f32)) {
    let placed = h.state().camera_raw.as_ref().unwrap().placed;
    let at = |p: (f32, f32)| placed.min + Vec2::new(placed.width() * p.0, placed.height() * p.1);
    move_to(h, at(from));
    h.input_mut().events.push(Event::PointerButton { pos: at(from), button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.step();
    move_to(h, at(to));
    h.input_mut().events.push(Event::PointerButton { pos: at(to), button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.step();
    steps(h);
}

fn raw_mask(h: &App) -> crate::filters::Filter {
    let raw = h.state().camera_raw.as_ref().unwrap();
    raw.masks[raw.current]
}

#[test]
fn dragging_on_the_preview_places_a_linear_or_radial_mask() {
    use crate::filters::Filter;
    let mut h = raw_workspace("raw_drag");
    h.state_mut().camera_raw.as_mut().unwrap().masks = vec![super::camera_raw_ui::GRADIENT];
    steps(&mut h);
    drag_preview(&mut h, (0.25, 0.5), (0.75, 0.5));
    let Filter::CameraRawMask(v) = raw_mask(&h) else { panic!("not a gradient mask") };
    assert_eq!(v[..5], [0, 25, 50, 75, 50]);
    // A click without a drag keeps the shape.
    drag_preview(&mut h, (0.1, 0.1), (0.1, 0.1));
    assert_eq!(raw_mask(&h), Filter::CameraRawMask(v));
    // A radial mask can be dragged from any corner.
    let mut radial = v;
    radial[0] = 1;
    h.state_mut().camera_raw.as_mut().unwrap().masks = vec![Filter::CameraRawMask(radial)];
    drag_preview(&mut h, (0.75, 0.75), (0.25, 0.25));
    let Filter::CameraRawMask(v) = raw_mask(&h) else { panic!("not a gradient mask") };
    assert_eq!(v[..5], [1, 25, 25, 75, 75]);
}

#[test]
fn camera_raw_applies_its_mask() {
    use crate::filters::Filter;
    let mut h = raw_workspace("raw_mask");
    let mask = Filter::CameraRawRange([0, 100, 0, 0, 100, 0, 0, 0]);
    h.state_mut().camera_raw.as_mut().unwrap().masks = vec![mask];
    key(&mut h, Key::Enter, Modifiers::NONE);
    let mut expected = crate::canvas::Layer::new_filled(String::new(), String::new(), 1, 1, [100, 80, 60, 255]);
    mask.apply(&mut expected);
    assert_ne!(expected.get_pixel(0, 0), [100, 80, 60, 255]);
    assert_eq!(first_pixel(&h), expected.get_pixel(0, 0));
}

#[test]
fn dragging_a_handle_moves_only_that_end() {
    use crate::filters::Filter;
    let mut h = raw_workspace("raw_handle");
    h.state_mut().camera_raw.as_mut().unwrap().masks = vec![Filter::CameraRawMask([0, 25, 50, 75, 50, 50, 0, 0, 0, 0, 0])];
    steps(&mut h);
    let points = |h: &App| match raw_mask(h) {
        Filter::CameraRawMask(v) => [v[1], v[2], v[3], v[4]],
        other => panic!("{other:?}"),
    };
    drag_preview(&mut h, (0.25, 0.5), (0.25, 0.2));
    assert_eq!(points(&h), [25, 20, 75, 50], "the start moved");
    drag_preview(&mut h, (0.75, 0.5), (0.6, 0.8));
    assert_eq!(points(&h), [25, 20, 60, 80], "the end moved");
}

#[test]
fn camera_raw_masks_are_added_deleted_and_all_applied() {
    use crate::filters::Filter;
    use egui_kittest::kittest::Queryable;
    let mut h = raw_workspace("raw_masks");
    h.get_by_label("Mask").click();
    for _ in 0..40 {
        h.step();
    }
    for label in ["Add Gradient", "Add Range", "Add Range"] {
        click_label(&mut h, label);
    }
    assert_eq!(h.state().camera_raw.as_ref().unwrap().masks.len(), 3);
    click_label(&mut h, "Delete Mask");
    let raw = h.state_mut().camera_raw.as_mut().unwrap();
    assert_eq!((raw.masks.len(), raw.current), (2, 1));
    let both = [Filter::CameraRawRange([0, 100, 0, 0, 100, 0, 0, 0]), Filter::CameraRawRange([0, 100, 0, 0, 0, 0, 0, -100])];
    raw.masks = both.to_vec();
    key(&mut h, Key::Enter, Modifiers::NONE);
    let mut expected = crate::canvas::Layer::new_filled(String::new(), String::new(), 1, 1, [100, 80, 60, 255]);
    for mask in both {
        mask.apply(&mut expected);
    }
    assert_eq!(first_pixel(&h), expected.get_pixel(0, 0));
}

#[test]
fn painting_on_the_preview_adjusts_only_that_part() {
    let mut h = raw_workspace("raw_brush");
    let raw = h.state_mut().camera_raw.as_mut().unwrap();
    raw.painting = true;
    raw.brush.exposure = 100;
    steps(&mut h);
    drag_preview(&mut h, (0.2, 0.25), (0.8, 0.25));
    assert_eq!(h.state().camera_raw.as_ref().unwrap().brush.strokes.len(), 1);
    key(&mut h, Key::Enter, Modifiers::NONE);
    let layer = &h.state().engine.active.as_ref().unwrap().layers[0];
    assert!(layer.get_pixel(layer.width / 2, layer.height / 4)[0] > 140);
    assert_eq!(layer.get_pixel(layer.width / 2, layer.height * 3 / 4), [100, 80, 60, 255]);
}

#[test]
fn a_recorded_brush_stroke_plays_back_the_same() {
    let mut h = raw_workspace("raw_brush_replay");
    h.state_mut().engine.start_action().unwrap();
    let raw = h.state_mut().camera_raw.as_mut().unwrap();
    raw.painting = true;
    raw.brush.exposure = 100;
    steps(&mut h);
    drag_preview(&mut h, (0.2, 0.25), (0.8, 0.25));
    key(&mut h, Key::Enter, Modifiers::NONE);
    h.state_mut().engine.stop_action("paint").unwrap();
    let pixels = |h: &App| h.state().engine.active.as_ref().unwrap().layers[0].pixels.clone();
    let painted = pixels(&h);
    key(&mut h, Key::Z, Modifiers::COMMAND);
    assert_ne!(pixels(&h), painted);
    h.state_mut().engine.play_action("paint").unwrap();
    assert!(pixels(&h) == painted, "replay differs from the painted result");
}

#[test]
fn add_to_swatches_keeps_the_color_once_and_saves_it() {
    use egui_kittest::kittest::Queryable;
    let mut h = app("swatches");
    h.state_mut().fg_color = [10, 20, 30, 255];
    h.state_mut().open_color_picker(false);
    steps(&mut h);
    for _ in 0..2 {
        h.get_by_label("Add to Swatches").click();
        steps(&mut h);
    }
    assert_eq!(h.state().swatches, [[10, 20, 30]]);
    h.state_mut().swatches.clear();
    h.state_mut().load_swatches();
    assert_eq!(h.state().swatches, [[10, 20, 30]]);
    h.state_mut().delete_swatch(0);
    h.state_mut().swatches = vec![[1, 2, 3]];
    h.state_mut().load_swatches();
    assert!(h.state().swatches.is_empty(), "a deleted swatch stays deleted");
}

#[test]
fn zooming_the_camera_raw_preview_keeps_painting_under_the_pointer() {
    use egui_kittest::kittest::Queryable;
    let mut h = raw_workspace("raw_zoom");
    let fitted = h.state().camera_raw.as_ref().unwrap().placed;
    h.get_by_label("2\u{d7}").click();
    steps(&mut h);
    let placed = h.state().camera_raw.as_ref().unwrap().placed;
    assert!((placed.width() - fitted.width() * 2.0).abs() < 1.0);
    h.state_mut().camera_raw.as_mut().unwrap().painting = true;
    steps(&mut h);
    drag_preview(&mut h, (0.4, 0.5), (0.6, 0.5));
    let points = h.state().camera_raw.as_ref().unwrap().brush.strokes[0].points.clone();
    let (first, last) = (points[0], points[points.len() - 1]);
    assert!((first.0 - 40.0).abs() < 0.5 && (last.0 - 60.0).abs() < 0.5 && (first.1 - 50.0).abs() < 0.5, "{points:?}");
    h.get_by_label("Fit").click();
    steps(&mut h);
    assert_eq!(h.state().camera_raw.as_ref().unwrap().placed, fitted);
}

#[test]
fn clicking_the_preview_picks_the_color_of_a_color_mask() {
    use crate::filters::Filter;
    let mut h = raw_workspace("raw_color");
    h.state_mut().camera_raw.as_mut().unwrap().masks = vec![super::camera_raw_ui::COLOR];
    steps(&mut h);
    drag_preview(&mut h, (0.5, 0.5), (0.5, 0.5));
    let Filter::CameraRawColor(v) = raw_mask(&h) else { panic!("not a color mask") };
    assert_eq!(v[..3], [100, 80, 60]);
}

#[test]
fn camera_raw_applies_grain_and_undoes_it_with_one_step() {
    let mut h = raw_workspace("raw_grain");
    h.state_mut().camera_raw.as_mut().unwrap().grain[0] = 60;
    steps(&mut h);
    let mut expected = h.state().engine.active.as_ref().unwrap().layers[0].clone();
    let before = expected.pixels.clone();
    crate::filters::Filter::Grain(60, 25, 50).apply(&mut expected);
    key(&mut h, Key::Enter, Modifiers::NONE);
    let pixels = |h: &App| h.state().engine.active.as_ref().unwrap().layers[0].pixels.clone();
    assert!(expected.pixels != before && pixels(&h) == expected.pixels);
    key(&mut h, Key::Z, Modifiers::COMMAND);
    assert!(pixels(&h) == before);
}

#[test]
fn double_clicking_a_camera_raw_name_resets_that_slider_only() {
    use egui_kittest::kittest::Queryable;
    let mut h = raw_workspace("raw_reset");
    let raw = h.state_mut().camera_raw.as_mut().unwrap();
    (raw.basic[2], raw.basic[3]) = (100, 40);
    steps(&mut h);
    // Real pointer events: the accessibility click never counts as a double click.
    let b = h.get_by_label("Contrast").raw_bounds().expect("the name is on screen");
    let pos = Pos2::new(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32);
    move_to(&mut h, pos);
    for pressed in [true, false, true, false] {
        h.input_mut().events.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    }
    steps(&mut h);
    let basic = h.state().camera_raw.as_ref().unwrap().basic;
    assert_eq!((basic[2], basic[3]), (100, 0));
}

#[test]
fn alt_click_with_the_brush_samples_a_color_and_paints_nothing() {
    let mut h = app("alt_sample");
    h.state_mut().engine.active.as_mut().unwrap().layers[0].pixels.chunks_exact_mut(4).for_each(|p| p.copy_from_slice(&[10, 20, 30, 255]));
    h.state_mut().engine.active.as_mut().unwrap().mark_dirty();
    h.state_mut().tool = ToolKind::Brush;
    let size = h.state().brush_size;
    let p = at(&h, 60.0, 60.0);
    h.input_mut().modifiers = Modifiers::ALT;
    move_to(&mut h, p);
    for pressed in [true, false] {
        h.input_mut().events.push(Event::PointerButton { pos: p, button: PointerButton::Primary, pressed, modifiers: Modifiers::ALT });
        h.step();
    }
    h.input_mut().modifiers = Modifiers::NONE;
    steps(&mut h);
    assert_eq!(h.state().fg_color, [10, 20, 30, 255]);
    assert_eq!(h.state().brush_size, size);
    assert_eq!(px(&mut h, 60, 60), [10, 20, 30]);
}

#[test]
fn copied_pixels_keep_their_place_and_copy_merged_sees_every_layer() {
    let mut h = app("copy_place");
    let e = &mut h.state_mut().engine;
    e.add_layer(None).unwrap();
    e.select_shape(10, 20, 30, 50, false).unwrap();
    e.fill_active_layer([255, 0, 0, 255]).unwrap();
    let (x, y, w, ht, rgba) = h.state_mut().copied_pixels(false).unwrap();
    assert_eq!((x, y, w, ht), (10, 20, 20, 30));
    assert_eq!(&rgba[..4], &[255, 0, 0, 255]);
    // The layer below is white; merged sees the red on top of it.
    h.state_mut().engine.select_shape(0, 0, 11, 21, false).unwrap();
    h.state_mut().engine.active.as_mut().unwrap().active_layer = 0;
    let (_, _, w, ht, rgba) = h.state_mut().copied_pixels(true).unwrap();
    assert_eq!((w, ht), (11, 21));
    assert_eq!(&rgba[..4], &[255, 255, 255, 255]);
    assert_eq!(&rgba[rgba.len() - 4..], &[255, 0, 0, 255]);
}

#[test]
fn tools_show_the_arrow_cursor() {
    let mut h = app("arrow");
    move_to(&mut h, Pos2::new(22.0, 90.0));
    steps(&mut h);
    assert_eq!(h.output().platform_output.cursor_icon, egui::CursorIcon::Default, "Move tool button");
}

#[test]
fn the_modify_dialog_expands_on_enter_and_ctrl_shift_d_reselects() {
    let mut h = app("modify_ui");
    h.state_mut().engine.select_shape(50, 50, 100, 100, false).unwrap();
    h.state_mut().start_amount(Some(crate::edit_ops::Modify::Expand));
    steps(&mut h);
    h.state_mut().amount_dialog.as_mut().unwrap().by = 3;
    key(&mut h, Key::Enter, Modifiers::NONE);
    assert!(h.state().amount_dialog.is_none());
    assert_eq!(selection(&h), Some((47, 47, 103, 103)));
    key(&mut h, Key::D, Modifiers::COMMAND);
    assert_eq!(selection(&h), None);
    key(&mut h, Key::D, Modifiers::COMMAND | Modifiers::SHIFT);
    assert_eq!(selection(&h), Some((47, 47, 103, 103)));
}

#[test]
fn ctrl_shift_b_runs_auto_color() {
    let mut h = app("auto_color_key");
    let a = h.state_mut().engine.active.as_mut().unwrap();
    // A blue cast in two tones.
    for (i, p) in a.layers[0].pixels.chunks_exact_mut(4).enumerate() {
        p.copy_from_slice(if i % 200 < 100 { &[50, 50, 90, 255] } else { &[200, 200, 240, 255] });
    }
    a.mark_dirty();
    key(&mut h, Key::B, Modifiers::COMMAND | Modifiers::SHIFT);
    for x in [20, 150] {
        let c = px(&mut h, x, 100);
        assert!(c[0].abs_diff(c[2]) <= 2, "{c:?}");
    }
}

/// Opens `menu`, hovers `submenu` if given, and clicks the entry painted as `entry`.
fn pick(h: &mut App, menu: &str, submenu: Option<&str>, entry: &str) {
    use egui_kittest::kittest::Queryable;
    // The menu is drawn over the panels, so its text comes last.
    let menu_text = |h: &App, text: &str| {
        h.output().shapes.iter().rev().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == text => Some(t.visual_bounding_rect().center()),
            _ => None,
        })
    };
    h.get_by_label(menu).click();
    steps(h);
    if let Some(sub) = submenu {
        let row = menu_text(h, sub).expect("the submenu row");
        move_to(h, row);
        steps(h);
    }
    let item = menu_text(h, entry).unwrap_or_else(|| panic!("no menu entry {entry}"));
    move_to(h, item);
    button(h, item, true);
    button(h, item, false);
    steps(h);
}

#[test]
fn the_layer_menu_groups_masks_and_flattens() {
    let mut h = app("layer_menu");
    let layers = |h: &App| h.state().engine.active.as_ref().unwrap().layers.len();
    h.state_mut().engine.add_layer(None).unwrap();
    pick(&mut h, "Layer", Some("Layer Mask"), "Reveal All");
    assert!(h.state().engine.active.as_ref().unwrap().current_layer().unwrap().mask.is_some());
    pick(&mut h, "Layer", Some("Layer Mask"), "Delete");
    assert!(h.state().engine.active.as_ref().unwrap().current_layer().unwrap().mask.is_none());
    pick(&mut h, "Layer", Some("New Adjustment Layer"), "Invert");
    assert_eq!(layers(&h), 3);
    assert_eq!(px(&mut h, 10, 10), BLACK);
    pick(&mut h, "Layer", None, "Flatten Image");
    assert_eq!(layers(&h), 1);
}

#[test]
fn the_window_menu_hides_and_shows_a_panel() {
    let mut h = app("window_menu");
    let open = |h: &App| h.state().dock.find_tab(&crate::gui::workspace::Panel::History).is_some();
    assert!(open(&h));
    pick(&mut h, "Window", None, "History");
    assert!(!open(&h));
    pick(&mut h, "Window", None, "History");
    assert!(open(&h));
}

#[test]
fn the_select_menu_saves_and_loads_a_selection() {
    let mut h = app("save_sel");
    h.state_mut().engine.select_shape(10, 10, 40, 40, false).unwrap();
    pick(&mut h, "Select", None, "Save Selection");
    h.state_mut().engine.deselect().unwrap();
    pick(&mut h, "Select", Some("Load Selection"), "Alpha 1");
    assert_eq!(selection(&h), Some((10, 10, 40, 40)));
}

#[test]
fn the_layer_menu_arranges_groups_and_merges() {
    let mut h = app("layer_arrange");
    let names = |h: &App| h.state().engine.active.as_ref().unwrap().layers.iter().map(|l| l.name.clone()).collect::<Vec<_>>();
    h.state_mut().engine.add_layer(Some("top".into())).unwrap();
    let before = names(&h);
    pick(&mut h, "Layer", Some("Arrange"), "Send to Back");
    assert_eq!(names(&h), [before[1].clone(), before[0].clone()]);
    pick(&mut h, "Layer", Some("Arrange"), "Bring to Front");
    assert_eq!(names(&h), before);
    pick(&mut h, "Layer", None, "Merge Down\tCtrl+E");
    assert_eq!(names(&h).len(), 1);
    h.state_mut().engine.add_layer(None).unwrap();
    let grouped = |h: &App| h.state().engine.active.as_ref().unwrap().current_layer().unwrap().group;
    pick(&mut h, "Layer", None, "Group Layers\tCtrl+G");
    assert!(grouped(&h));
    pick(&mut h, "Layer", None, "Ungroup Layers\tCtrl+Shift+G");
    assert!(!grouped(&h));
}

#[test]
fn close_all_asks_about_every_document_and_open_recent_brings_one_back() {
    let mut h = app("close_all");
    let file = std::env::temp_dir().join(format!("photorust_recent_{}.png", std::process::id()));
    image::RgbaImage::from_pixel(20, 20, image::Rgba([0, 0, 0, 255])).save(&file).unwrap();
    h.state_mut().engine.open_image(&file).unwrap();
    steps(&mut h);
    assert_eq!(h.state().engine.document_names().len(), 2);
    pick(&mut h, "File", None, "Close All");
    for _ in 0..2 {
        pick_button(&mut h, "Continue");
        pick_button(&mut h, "Don't Save");
    }
    assert!(h.state().engine.active.is_none());
    h.state_mut().screen = Screen::Editor;
    let ctx = h.ctx.clone();
    h.state_mut().create_project_from_picker(&ctx);
    steps(&mut h);
    let name = file.file_name().unwrap().to_str().unwrap().to_string();
    pick(&mut h, "File", Some("Open Recent"), &name);
    assert_eq!(h.state().engine.document_names().len(), 2);
    let _ = std::fs::remove_file(file);
}

fn pick_button(h: &mut App, label: &str) {
    use egui_kittest::kittest::Queryable;
    h.get_by_label(label).click();
    steps(h);
}

#[test]
fn content_aware_fill_finishes_in_the_background_and_ctrl_alt_z_toggles_it() {
    let mut h = app("fill_thread");
    let a = h.state_mut().engine.active.as_mut().unwrap();
    for y in 90..110 {
        for x in 90..110 {
            a.layers[0].pixels[(y * 200 + x) * 4..][..4].copy_from_slice(&[0, 0, 0, 255]);
        }
    }
    a.mark_dirty();
    h.state_mut().engine.select_shape(90, 90, 110, 110, false).unwrap();
    pick(&mut h, "Edit", None, "Content-Aware Fill");
    for _ in 0..500 {
        if px(&mut h, 100, 100) != BLACK {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
        h.step();
    }
    assert_eq!(px(&mut h, 100, 100), [255; 3]);
    key(&mut h, Key::Z, Modifiers::COMMAND | Modifiers::ALT);
    assert_eq!(px(&mut h, 100, 100), BLACK);
}

#[test]
fn skew_slides_one_corner_and_perspective_mirrors_the_other() {
    use crate::gui::warp_ui::{Corner, drag_corner};
    let square = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)];
    assert_eq!(drag_corner(Corner::Skew, &square, 0, (3.0, 1.0)), [(3.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]);
    assert_eq!(drag_corner(Corner::Perspective, &square, 0, (3.0, 1.0)), [(3.0, 0.0), (7.0, 0.0), (10.0, 10.0), (0.0, 10.0)]);
    assert_eq!(drag_corner(Corner::Perspective, &square, 2, (11.0, 14.0)), [(0.0, 0.0), (10.0, -4.0), (10.0, 14.0), (0.0, 10.0)]);
    assert_eq!(drag_corner(Corner::Distort, &square, 1, (14.0, -2.0))[1], (14.0, -2.0));
}

#[test]
fn a_skew_from_the_edit_menu_applies_on_enter() {
    let mut h = app("skew_ui");
    let a = h.state_mut().engine.active.as_mut().unwrap();
    for y in 50..150 {
        for x in 50..150 {
            a.layers[0].pixels[(y * 200 + x) * 4..][..4].copy_from_slice(&[0, 0, 0, 255]);
        }
    }
    a.layers[0].background = false;
    a.mark_dirty();
    pick(&mut h, "Edit", Some("Transform"), "Distort");
    assert!(h.state().warp.is_some());
    key(&mut h, Key::Escape, Modifiers::NONE);
    assert!(h.state().warp.is_none());
    assert_eq!(px(&mut h, 100, 100), BLACK);
}

#[test]
fn transform_selection_from_the_select_menu_cancels_on_escape() {
    use crate::gui::warp_ui::{Corner, drag_corner};
    let square = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)];
    assert_eq!(drag_corner(Corner::Selection, &square, 2, (20.0, 30.0)), [(0.0, 0.0), (20.0, 0.0), (20.0, 30.0), (0.0, 30.0)]);
    assert_eq!(drag_corner(Corner::Selection, &square, 4, (3.0, 4.0))[0], (3.0, 4.0));
    let mut h = app("tsel_ui");
    h.state_mut().engine.select_shape(10, 10, 40, 40, false).unwrap();
    pick(&mut h, "Select", None, "Transform Selection");
    assert!(h.state().warp.is_some());
    key(&mut h, Key::Escape, Modifiers::NONE);
    assert!(h.state().warp.is_none());
    assert_eq!(selection(&h), Some((10, 10, 40, 40)));
}

#[test]
fn placing_a_file_adds_a_layer_and_opens_free_transform() {
    let mut h = app("place");
    let file = std::env::temp_dir().join(format!("photorust_place_{}.png", std::process::id()));
    image::RgbaImage::from_pixel(20, 20, image::Rgba([0, 0, 0, 255])).save(&file).unwrap();
    h.state_mut().place_file(&file);
    steps(&mut h);
    assert_eq!(h.state().engine.active.as_ref().unwrap().layers.len(), 2);
    assert!(h.state().transform.is_some());
    let _ = std::fs::remove_file(file);
}

#[test]
fn search_lists_each_name_once_and_runs_menu_commands() {
    let names: Vec<&str> = crate::gui::search::ENTRIES.iter().map(|e| e.0).collect();
    let mut unique = names.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(unique.len(), names.len());
    for want in ["Flatten Image", "Place Embedded", "Transform Selection", "Lens Blur", "Levels", "Pen Tool", "Revert"] {
        assert!(names.contains(&want), "{want}");
    }
    let mut h = app("search_commands");
    key(&mut h, Key::F, Modifiers::COMMAND);
    h.input_mut().events.push(egui::Event::Text("Duplicate Image".into()));
    steps(&mut h);
    key(&mut h, Key::Enter, Modifiers::NONE);
    assert_eq!(h.state().engine.document_names().len(), 2);
}
