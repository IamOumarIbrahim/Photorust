//! The command API and the headless host. Expected values come from the requirements.
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command as Process, Stdio};

use photorust::command::Session;
use photorust::config::ConfigStore;
use photorust::engine::RustEngine;
use photorust::projects::ProjectsStore;
use serde_json::{Value, json};

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("photorust-cmd-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn session(dir: &std::path::Path) -> Session {
    Session::new(RustEngine::new(ProjectsStore::new(dir.into()), ConfigStore::new(dir.join("config.toml"))))
}

fn ok(s: &mut Session, cmd: Value) -> Value {
    s.execute_json(&cmd.to_string()).unwrap_or_else(|e| panic!("{cmd}: {e}"))
}

fn err(s: &mut Session, cmd: Value) -> String {
    s.execute_json(&cmd.to_string()).expect_err(&cmd.to_string())
}

fn new_doc(s: &mut Session) {
    ok(s, json!({"cmd":"create","name":"t","width":64,"height":32,"background":[255,255,255,255]}));
}

fn ids(s: &mut Session) -> Vec<String> {
    let state = ok(s, json!({"cmd":"state"}));
    state["layers"].as_array().unwrap().iter().map(|l| l["id"].as_str().unwrap().to_string()).collect()
}

fn add(s: &mut Session) -> String {
    ok(s, json!({"cmd":"add_layer"}))["id"].as_str().unwrap().to_string()
}

fn pixel(s: &mut Session, dir: &std::path::Path, x: u32, y: u32) -> [u8; 4] {
    let path = dir.join("pixel.png");
    ok(s, json!({"cmd":"preview","path":path,"overwrite":true}));
    image::open(path).unwrap().to_rgba8().get_pixel(x, y).0
}

fn red_box(layer: &str) -> Value {
    json!({"cmd":"draw_shape","layer":layer,"shape":"rect","x0":4,"y0":4,"x1":20,"y1":20,"color":[255,0,0,255],"filled":true})
}

#[test]
fn a_snapshot_returns_to_that_state_and_can_be_undone() {
    let dir = temp("snapshot");
    let mut s = session(&dir);
    doc_on(&mut s, [200, 200, 200, 255]);
    let bg = ids(&mut s)[0].clone();
    assert_eq!(ok(&mut s, json!({"cmd":"snapshot"}))["name"], "Snapshot 1");
    ok(&mut s, json!({"cmd":"apply_filter","layer":bg,"filter":"Invert"}));
    ok(&mut s, json!({"cmd":"restore_snapshot","name":"Snapshot 1"}));
    assert_eq!(pixel(&mut s, &dir, 1, 1), [200, 200, 200, 255]);
    ok(&mut s, json!({"cmd":"undo"}));
    assert_eq!(pixel(&mut s, &dir, 1, 1), [55, 55, 55, 255]);
    assert!(err(&mut s, json!({"cmd":"restore_snapshot","name":"Snapshot 9"})).contains("no snapshot"));
}

#[test]
fn a_selection_is_saved_as_a_channel_and_loaded_again_after_reopening() {
    let dir = temp("channel");
    let mut s = session(&dir);
    new_doc(&mut s);
    assert!(err(&mut s, json!({"cmd":"save_selection"})).contains("selection"));
    ok(&mut s, json!({"cmd":"select_rect","x0":2,"y0":3,"x1":10,"y1":12}));
    assert_eq!(ok(&mut s, json!({"cmd":"save_selection"}))["name"], "Alpha 1");
    ok(&mut s, json!({"cmd":"select_rect","x0":0,"y0":0,"x1":64,"y1":32}));
    let project = ok(&mut s, json!({"cmd":"save"}))["project_id"].clone();
    let mut other = session(&dir);
    ok(&mut other, json!({"cmd":"open","project_id":project}));
    assert_eq!(ids(&mut other).len(), 1, "a channel is not a layer");
    ok(&mut other, json!({"cmd":"load_selection","name":"Alpha 1"}));
    let sel = ok(&mut other, json!({"cmd":"state"}))["selection"].clone();
    assert_eq!([&sel["x0"], &sel["y0"], &sel["x1"], &sel["y1"]], [2, 3, 10, 12]);
    ok(&mut other, json!({"cmd":"delete_channel","name":"Alpha 1"}));
    assert!(err(&mut other, json!({"cmd":"load_selection","name":"Alpha 1"})).contains("no channel"));
    ok(&mut other, json!({"cmd":"undo"}));
    ok(&mut other, json!({"cmd":"load_selection","name":"Alpha 1"}));
}

#[test]
fn a_gradient_follows_its_stops_and_opacity() {
    let mut s = session(&temp("gradient"));
    new_doc(&mut s);
    assert!(err(&mut s, json!({"cmd":"gradient","from":[0,0],"to":[64,0],"stops":[]})).contains("two stops"));
    ok(&mut s, json!({"cmd":"gradient","from":[0,0],"to":[64,0],"stops":[
        {"at":0.0,"color":[255,0,0]},{"at":0.5,"color":[0,255,0]},{"at":1.0,"color":[0,0,255]}]}));
    ok(&mut s, json!({"cmd":"undo"}));
}

#[test]
fn create_reports_canvas_and_background() {
    let dir = temp("create");
    let mut s = session(&dir);
    new_doc(&mut s);
    let state = ok(&mut s, json!({"cmd":"state"}));
    assert_eq!((state["width"].as_u64(), state["height"].as_u64()), (Some(64), Some(32)));
    assert_eq!(state["layers"].as_array().unwrap().len(), 1);
    assert_eq!(state["selection"], Value::Null);
}

#[test]
fn bad_input_is_refused_and_changes_nothing() {
    let dir = temp("bad");
    let mut s = session(&dir);
    err(&mut s, json!({"cmd":"state"}));
    err(&mut s, json!({"cmd":"create","name":"t","width":15,"height":32}));
    err(&mut s, json!({"cmd":"create","name":"t","width":8193,"height":32}));
    new_doc(&mut s);
    let bg = ids(&mut s)[0].clone();
    assert!(s.execute_json("not json").is_err());
    err(&mut s, json!({"cmd":"nope"}));
    err(&mut s, json!({"cmd":"state","extra":1}));
    err(&mut s, json!({"cmd":"add_layer","above":"missing"}));
    err(&mut s, json!({"cmd":"delete_layer","layer":"missing"}));
    err(&mut s, json!({"cmd":"delete_layer","layer":bg}));
    err(&mut s, json!({"cmd":"move_layer","layer":bg,"to":5}));
    err(&mut s, json!({"cmd":"apply_filter","layer":bg,"filter":{"GaussianBlur":0}}));
    err(&mut s, json!({"cmd":"apply_filter","layer":bg,"filter":{"GaussianBlur":101}}));
    err(&mut s, json!({"cmd":"apply_filter","layer":bg,"filter":{"BrightnessContrast":[101,0]}}));
    err(&mut s, json!({"cmd":"add_adjustment","filter":{"Levels":[200,100,100]}}));
    err(&mut s, json!({"cmd":"add_adjustment","filter":{"Levels":[100,100,100]}}));
    err(&mut s, json!({"cmd":"draw_shape","layer":bg,"shape":"ellipse","x0":500,"y0":4,"x1":600,"y1":20,"color":[0,0,0,255]}));
    err(&mut s, json!({"cmd":"preview","path":dir.join("p.png"),"max_dim":0}));
    err(&mut s, json!({"cmd":"undo"}));
    err(&mut s, json!({"cmd":"redo"}));
    err(&mut s, json!({"cmd":"end_group"}));
    assert_eq!(ok(&mut s, json!({"cmd":"state"}))["history"], json!([]));
}

#[test]
fn layers_can_be_added_moved_and_deleted_by_id() {
    let dir = temp("layers");
    let mut s = session(&dir);
    new_doc(&mut s);
    let bg = ids(&mut s)[0].clone();
    let (a, b) = (add(&mut s), add(&mut s));
    assert_eq!(ids(&mut s), [bg.clone(), a.clone(), b.clone()]);
    ok(&mut s, json!({"cmd":"move_layer","layer":b,"to":1}));
    assert_eq!(ids(&mut s), [bg.clone(), b.clone(), a.clone()]);
    ok(&mut s, json!({"cmd":"delete_layer","layer":b}));
    assert_eq!(ids(&mut s), [bg, a]);
}

#[test]
fn shape_filter_and_adjustment_change_the_picture() {
    let dir = temp("draw");
    let mut s = session(&dir);
    new_doc(&mut s);
    let layer = add(&mut s);
    ok(&mut s, red_box(&layer));
    assert_eq!(pixel(&mut s, &dir, 10, 10), [255, 0, 0, 255]);
    assert_eq!(pixel(&mut s, &dir, 40, 10), [255, 255, 255, 255]);
    ok(&mut s, json!({"cmd":"apply_filter","layer":layer,"filter":"Invert"}));
    assert_eq!(pixel(&mut s, &dir, 10, 10), [0, 255, 255, 255]);
    ok(&mut s, json!({"cmd":"add_adjustment","filter":"Invert"}));
    assert_eq!(pixel(&mut s, &dir, 10, 10), [255, 0, 0, 255]);
    ok(&mut s, json!({"cmd":"undo"}));
    ok(&mut s, json!({"cmd":"undo"}));
    assert_eq!(pixel(&mut s, &dir, 10, 10), [255, 0, 0, 255]);
    ok(&mut s, json!({"cmd":"redo"}));
    assert_eq!(pixel(&mut s, &dir, 10, 10), [0, 255, 255, 255]);
}

#[test]
fn shapes_are_refused_on_a_locked_layer() {
    let dir = temp("lock");
    let mut s = session(&dir);
    new_doc(&mut s);
    let layer = add(&mut s);
    ok(&mut s, json!({"cmd":"set_locked","layer":layer,"locked":true}));
    err(&mut s, red_box(&layer));
    assert_eq!(pixel(&mut s, &dir, 10, 10), [255, 255, 255, 255]);
}

#[test]
fn a_group_is_one_undo_step() {
    let dir = temp("group");
    let mut s = session(&dir);
    new_doc(&mut s);
    ok(&mut s, json!({"cmd":"begin_group"}));
    let layer = add(&mut s);
    ok(&mut s, red_box(&layer));
    err(&mut s, json!({"cmd":"undo"}));
    err(&mut s, json!({"cmd":"begin_group"}));
    ok(&mut s, json!({"cmd":"end_group"}));
    assert_eq!(ok(&mut s, json!({"cmd":"state"}))["history"], json!(["Agent Task"]));
    ok(&mut s, json!({"cmd":"undo"}));
    assert_eq!(ids(&mut s).len(), 1);
    ok(&mut s, json!({"cmd":"redo"}));
    assert_eq!(pixel(&mut s, &dir, 10, 10), [255, 0, 0, 255]);
}

#[test]
fn a_group_longer_than_the_undo_limit_still_undoes_completely() {
    let dir = temp("longgroup");
    let mut s = session(&dir);
    new_doc(&mut s);
    ok(&mut s, json!({"cmd":"begin_group"}));
    (0..40).for_each(|_| {
        add(&mut s);
    });
    ok(&mut s, json!({"cmd":"end_group"}));
    ok(&mut s, json!({"cmd":"undo"}));
    assert_eq!(ids(&mut s).len(), 1);
}

#[test]
fn existing_files_need_confirmation() {
    let dir = temp("confirm");
    let mut s = session(&dir);
    new_doc(&mut s);
    let out = dir.join("out.png");
    std::fs::write(&out, b"keep me").unwrap();
    err(&mut s, json!({"cmd":"export","path":out}));
    err(&mut s, json!({"cmd":"preview","path":out}));
    assert_eq!(std::fs::read(&out).unwrap(), b"keep me");
    ok(&mut s, json!({"cmd":"export","path":out,"overwrite":true}));
    assert_eq!(image::open(&out).unwrap().width(), 64);
    err(&mut s, json!({"cmd":"export","path":dir.join("out.xyz")}));
    ok(&mut s, json!({"cmd":"save"}));
    err(&mut s, json!({"cmd":"save"}));
    ok(&mut s, json!({"cmd":"save","overwrite":true}));
}

#[test]
fn a_reopened_project_keeps_ids_and_never_repeats_one() {
    let dir = temp("reopen");
    let mut s = session(&dir);
    new_doc(&mut s);
    let made: Vec<String> = (0..5).map(|_| add(&mut s)).collect();
    for layer in &made[..4] {
        ok(&mut s, json!({"cmd":"delete_layer","layer":layer}));
    }
    let project = ok(&mut s, json!({"cmd":"save"}))["project_id"].clone();
    let before = ids(&mut s);
    let mut s = session(&dir);
    ok(&mut s, json!({"cmd":"open","project_id":project}));
    assert_eq!(ids(&mut s), before);
    (0..5).for_each(|_| {
        add(&mut s);
    });
    let mut all = ids(&mut s);
    let count = all.len();
    all.sort();
    all.dedup();
    assert_eq!(all.len(), count, "an id is used twice");
}

#[test]
fn preview_of_one_layer_is_scaled() {
    let dir = temp("preview");
    let mut s = session(&dir);
    new_doc(&mut s);
    let layer = add(&mut s);
    let path = dir.join("layer.png");
    ok(&mut s, json!({"cmd":"preview","path":path,"layer":layer,"max_dim":32}));
    let img = image::open(path).unwrap().to_rgba8();
    assert_eq!(img.dimensions(), (32, 16));
    assert_eq!(img.get_pixel(0, 0).0[3], 0);
}

#[test]
fn headless_create_edit_preview_undo_export() {
    let dir = temp("headless");
    let lines = [
        json!({"cmd":"create","name":"e2e","width":64,"height":32,"background":[255,255,255,255]}).to_string(),
        "garbage".to_string(),
        json!({"cmd":"apply_filter","layer":"layer-0","filter":"Invert"}).to_string(),
        json!({"cmd":"preview","path":dir.join("p.png")}).to_string(),
        json!({"cmd":"undo"}).to_string(),
        json!({"cmd":"export","path":dir.join("e.png")}).to_string(),
    ];
    let mut child = Process::new(env!("CARGO_BIN_EXE_photorust-headless"))
        .arg("--data-dir")
        .arg(&dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all((lines.join("\n") + "\n").as_bytes()).unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let oks: Vec<bool> = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap()["ok"].as_bool().unwrap())
        .collect();
    assert_eq!(oks, [true, false, true, true, true, true]);
    assert_eq!(image::open(dir.join("p.png")).unwrap().to_rgba8().get_pixel(1, 1).0, [0, 0, 0, 255]);
    assert_eq!(image::open(dir.join("e.png")).unwrap().to_rgba8().get_pixel(1, 1).0, [255, 255, 255, 255]);
}

fn black_share(s: &mut Session, dir: &std::path::Path) -> (f32, Vec<u8>) {
    let path = dir.join("share.png");
    ok(s, json!({"cmd":"preview","path":path,"overwrite":true}));
    let raw = image::open(path).unwrap().to_rgba8().into_raw();
    assert!(raw.chunks(4).all(|p| p == [0, 0, 0, 255] || p == [255, 255, 255, 255]), "Dissolve never mixes colors");
    (raw.chunks(4).filter(|p| p[0] == 0).count() as f32 / (raw.len() / 4) as f32, raw)
}

#[test]
fn dissolve_scatters_by_opacity_and_survives_psd() {
    let dir = temp("dissolve");
    let mut s = session(&dir);
    new_doc(&mut s);
    let layer = add(&mut s);
    ok(&mut s, json!({"cmd":"draw_shape","layer":layer,"shape":"rect","x0":0,"y0":0,"x1":63,"y1":31,"color":[0,0,0,255],"filled":true}));
    ok(&mut s, json!({"cmd":"set_blend_mode","layer":layer,"mode":"Dissolve"}));
    assert_eq!(black_share(&mut s, &dir).0, 1.0);
    ok(&mut s, json!({"cmd":"set_opacity","layer":layer,"opacity":0.5}));
    let (share, first) = black_share(&mut s, &dir);
    assert!((0.4..0.6).contains(&share), "{share}");
    assert_eq!(black_share(&mut s, &dir).1, first, "the same pixels every time");
    let psd = dir.join("d.psd");
    ok(&mut s, json!({"cmd":"export","path":psd}));
    ok(&mut s, json!({"cmd":"open","path":psd}));
    assert_eq!(black_share(&mut s, &dir).1, first);
}

#[test]
fn opacity_and_blend_mode_are_checked_and_undoable() {
    let dir = temp("opacity");
    let mut s = session(&dir);
    new_doc(&mut s);
    let layer = add(&mut s);
    ok(&mut s, red_box(&layer));
    err(&mut s, json!({"cmd":"set_opacity","layer":layer,"opacity":1.5}));
    err(&mut s, json!({"cmd":"set_opacity","layer":layer,"opacity":-0.1}));
    err(&mut s, json!({"cmd":"set_blend_mode","layer":layer,"mode":"Nope"}));
    ok(&mut s, json!({"cmd":"set_opacity","layer":layer,"opacity":0.0}));
    assert_eq!(pixel(&mut s, &dir, 10, 10), [255, 255, 255, 255]);
    ok(&mut s, json!({"cmd":"undo"}));
    assert_eq!(pixel(&mut s, &dir, 10, 10), [255, 0, 0, 255]);
    ok(&mut s, json!({"cmd":"set_locked","layer":layer,"locked":true}));
    err(&mut s, json!({"cmd":"set_opacity","layer":layer,"opacity":0.5}));
    err(&mut s, json!({"cmd":"set_blend_mode","layer":layer,"mode":"Multiply"}));
}

fn box_in(layer: &str, color: [u8; 4]) -> Value {
    json!({"cmd":"draw_shape","layer":layer,"shape":"rect","x0":4,"y0":4,"x1":20,"y1":20,"color":color,"filled":true})
}

fn doc_on(s: &mut Session, background: [u8; 4]) {
    ok(s, json!({"cmd":"create","name":"g","width":64,"height":32,"background":background}));
}

/// Puts `layer` in a new group and returns the group's id.
fn group(s: &mut Session, layer: &str) -> String {
    ok(s, json!({"cmd":"group_layer","layer":layer}));
    let state = ok(s, json!({"cmd":"state"}));
    let found = state["layers"].as_array().unwrap().iter().find(|l| l["kind"] == "group").unwrap().clone();
    assert_eq!(found["pass_through"], true, "a new group is Pass Through");
    found["id"].as_str().unwrap().to_string()
}

#[test]
fn group_opacity_fades_the_group_as_one_picture() {
    let dir = temp("group-opacity");
    let mut s = session(&dir);
    doc_on(&mut s, [255, 255, 255, 255]);
    let red = add(&mut s);
    ok(&mut s, box_in(&red, [255, 0, 0, 255]));
    let g = group(&mut s, &red);
    let blue = add(&mut s);
    ok(&mut s, box_in(&blue, [0, 0, 255, 255]));
    let state = ok(&mut s, json!({"cmd":"state"}));
    assert!(state["layers"].as_array().unwrap().iter().any(|l| l["id"] == blue && l["parent"] == g));
    ok(&mut s, json!({"cmd":"set_opacity","layer":g,"opacity":0.5}));
    // Blue hides red inside the group, then the result is half way to white.
    for mode in [None, Some("Normal")] {
        if let Some(mode) = mode {
            ok(&mut s, json!({"cmd":"set_blend_mode","layer":g,"mode":mode}));
        }
        assert_eq!(pixel(&mut s, &dir, 10, 10), [128, 128, 255, 255]);
        assert_eq!(pixel(&mut s, &dir, 40, 10), [255, 255, 255, 255]);
    }
}

#[test]
fn pass_through_lets_member_modes_reach_below_and_other_modes_isolate() {
    let dir = temp("pass-through");
    let mut s = session(&dir);
    doc_on(&mut s, [255, 0, 0, 255]);
    let cyan = add(&mut s);
    ok(&mut s, box_in(&cyan, [0, 255, 255, 255]));
    ok(&mut s, json!({"cmd":"set_blend_mode","layer":cyan,"mode":"Multiply"}));
    let g = group(&mut s, &cyan);
    assert_eq!(pixel(&mut s, &dir, 10, 10), [0, 0, 0, 255]);
    ok(&mut s, json!({"cmd":"set_blend_mode","layer":g,"mode":"Normal"}));
    assert_eq!(pixel(&mut s, &dir, 10, 10), [0, 255, 255, 255]);
    ok(&mut s, json!({"cmd":"set_blend_mode","layer":g,"mode":"Multiply"}));
    assert_eq!(pixel(&mut s, &dir, 10, 10), [0, 0, 0, 255]);
    assert_eq!(pixel(&mut s, &dir, 40, 10), [255, 0, 0, 255]);
    ok(&mut s, json!({"cmd":"set_pass_through","layer":g}));
    ok(&mut s, json!({"cmd":"undo"}));
    let mode_of = |s: &mut Session| {
        let state = ok(s, json!({"cmd":"state"}));
        state["layers"].as_array().unwrap().iter().find(|l| l["id"] == g).unwrap()["pass_through"].clone()
    };
    assert_eq!(mode_of(&mut s), false);
    assert!(err(&mut s, json!({"cmd":"set_pass_through","layer":cyan})).contains("group"));
    // The choice survives PSD both ways.
    for (pass, name) in [(false, "a.psd"), (true, "b.psd")] {
        if pass {
            ok(&mut s, json!({"cmd":"set_pass_through","layer":g}));
        }
        let path = dir.join(name);
        ok(&mut s, json!({"cmd":"export","path":path}));
        let mut other = session(&dir);
        ok(&mut other, json!({"cmd":"open","path":path}));
        let state = ok(&mut other, json!({"cmd":"state"}));
        let read = state["layers"].as_array().unwrap().iter().find(|l| l["kind"] == "group").unwrap().clone();
        assert_eq!(read["pass_through"], pass);
    }
}

#[test]
fn minimum_spreads_dark_pixels_in_a_round_shape() {
    let dir = temp("minimum");
    let mut s = session(&dir);
    new_doc(&mut s);
    let background = ids(&mut s)[0].clone();
    ok(&mut s, json!({"cmd":"draw_shape","layer":background,"shape":"rect","x0":10,"y0":10,"x1":10,"y1":10,"color":[0,0,0,255],"filled":true}));
    ok(&mut s, json!({"cmd":"apply_filter","layer":background,"filter":{"Minimum":2}}));
    for (x, y) in [(10, 10), (12, 10), (10, 8), (11, 11)] {
        assert_eq!(pixel(&mut s, &dir, x, y), [0, 0, 0, 255], "at {x},{y}");
    }
    for (x, y) in [(13, 10), (10, 7), (12, 12)] {
        assert_eq!(pixel(&mut s, &dir, x, y), [255, 255, 255, 255], "at {x},{y}");
    }
    for radius in [0, 21] {
        assert!(err(&mut s, json!({"cmd":"apply_filter","layer":background,"filter":{"Minimum":radius}})).contains("range"));
    }
}

#[test]
fn fade_weakens_the_last_pixel_edit_and_is_one_undo_step() {
    let dir = temp("fade");
    let mut s = session(&dir);
    doc_on(&mut s, [200, 200, 200, 255]);
    let bg = ids(&mut s)[0].clone();
    assert!(err(&mut s, json!({"cmd":"fade","opacity":0.5})).contains("Nothing to fade"));
    ok(&mut s, json!({"cmd":"apply_filter","layer":bg,"filter":"Invert"}));
    ok(&mut s, json!({"cmd":"fade","opacity":0.5}));
    // Half way from 200 to its inverse, 55.
    assert_eq!(pixel(&mut s, &dir, 1, 1), [128, 128, 128, 255]);
    ok(&mut s, json!({"cmd":"undo"}));
    assert_eq!(pixel(&mut s, &dir, 1, 1), [55, 55, 55, 255]);
    // 200 multiplied by 55 is 43.
    ok(&mut s, json!({"cmd":"fade","opacity":1.0,"mode":"Multiply"}));
    assert_eq!(pixel(&mut s, &dir, 1, 1), [43, 43, 43, 255]);
    assert!(err(&mut s, json!({"cmd":"fade","opacity":1.5})).contains("from 0 to 1"));
    // Adding a layer is not a pixel edit.
    add(&mut s);
    assert!(err(&mut s, json!({"cmd":"fade","opacity":0.5})).contains("Nothing to fade"));
}

#[test]
fn levels_on_a_mask_rotation_and_adjustment_presets() {
    let mut s = session(&temp("batch8"));
    new_doc(&mut s);
    assert!(err(&mut s, json!({"cmd":"levels_mask","black":0,"gamma":100,"white":255})).contains("no mask"));
    assert!(err(&mut s, json!({"cmd":"save_adjustment_preset"})).contains("no adjustment"));
    assert!(err(&mut s, json!({"cmd":"apply_adjustment_preset","name":"Nope"})).contains("no preset"));
    ok(&mut s, json!({"cmd":"rotate_layer","degrees":90}));
    ok(&mut s, json!({"cmd":"undo"}));
}

#[test]
fn noise_gradient_repeats_by_seed_and_presets_can_be_deleted() {
    let mut s = session(&temp("noise"));
    new_doc(&mut s);
    ok(&mut s, json!({"cmd":"noise_gradient","from":[0,0],"to":[100,0],"seed":7,"roughness":0.5}));
    assert!(err(&mut s, json!({"cmd":"noise_gradient","from":[0,0],"to":[0,0],"seed":7,"roughness":0.5})).contains("too close"));
    assert!(err(&mut s, json!({"cmd":"delete_adjustment_preset","name":"Nope"})).contains("no preset"));
}

#[test]
fn black_and_white_weighs_each_colour_by_its_slider() {
    let dir = temp("bwmix");
    let mut s = session(&dir);
    new_doc(&mut s);
    let bg = ids(&mut s)[0].clone();
    // Photoshop defaults: Reds 40 %, Yellows 60 %.
    for (color, want) in [([255, 0, 0, 255], 102), ([255, 255, 0, 255], 153)] {
        ok(&mut s, json!({"cmd":"draw_shape","layer":bg,"shape":"rect","x0":0,"y0":0,"x1":10,"y1":10,"color":color,"filled":true}));
        ok(&mut s, json!({"cmd":"apply_filter","layer":bg,"filter":{"BlackWhiteMix":[40,60,40,60,20,80]}}));
        assert_eq!(pixel(&mut s, &dir, 5, 5), [want, want, want, 255]);
    }
    err(&mut s, json!({"cmd":"apply_filter","layer":bg,"filter":{"BlackWhiteMix":[301,0,0,0,0,0]}}));
}

#[test]
fn black_and_white_tint_colours_the_gray_and_keeps_its_lightness() {
    let dir = temp("bwtint");
    let mut s = session(&dir);
    new_doc(&mut s);
    let bg = ids(&mut s)[0].clone();
    // Red turns into gray 102; the tint (lightness 130) is moved down to 102.
    // White stays white, because no color is that light.
    for (color, want) in [([255, 0, 0, 255], [172, 72, 72, 255]), ([255, 255, 255, 255], [255, 255, 255, 255])] {
        ok(&mut s, json!({"cmd":"draw_shape","layer":bg,"shape":"rect","x0":0,"y0":0,"x1":10,"y1":10,"color":color,"filled":true}));
        ok(&mut s, json!({"cmd":"apply_filter","layer":bg,"filter":{"BlackWhiteTint":[[40,60,40,60,20,80],[200,100,100]]}}));
        assert_eq!(pixel(&mut s, &dir, 5, 5), want);
    }
    err(&mut s, json!({"cmd":"apply_filter","layer":bg,"filter":{"BlackWhiteTint":[[301,0,0,0,0,0],[200,100,100]]}}));
}

#[test]
fn healing_stroke_takes_the_color_around_it_and_cloning_does_not() {
    let dir = temp("healbrush");
    let mut s = session(&dir);
    new_doc(&mut s);
    let bg = ids(&mut s)[0].clone();
    for (x0, x1, color) in [(0, 20, [50, 50, 50, 255]), (20, 40, [200, 200, 200, 255])] {
        ok(&mut s, json!({"cmd":"draw_shape","layer":bg,"shape":"rect","x0":x0,"y0":0,"x1":x1,"y1":20,"color":color,"filled":true}));
    }
    // Paint at x 30 with pixels read from 20 to the left, where it is dark.
    let stroke = |heal: bool| json!({"cmd":"clone_stroke","source":[10,10],"points":[[30,10],[31,10]],"size":8,"hardness":1.0,"heal":heal});
    ok(&mut s, stroke(false));
    assert_eq!(pixel(&mut s, &dir, 30, 10), [50, 50, 50, 255]);
    ok(&mut s, json!({"cmd":"undo"}));
    ok(&mut s, stroke(true));
    assert_eq!(pixel(&mut s, &dir, 30, 10), [200, 200, 200, 255]);
    assert!(err(&mut s, json!({"cmd":"clone_stroke","source":[10,10],"points":[],"size":8})).contains("point"));
    assert!(err(&mut s, json!({"cmd":"clone_stroke","source":[10,10],"points":[[30,10]],"size":0})).contains("size"));
}

#[test]
fn brush_stroke_keeps_opacity_flow_tip_and_smoothing() {
    let dir = temp("brushstroke");
    let mut s = session(&dir);
    new_doc(&mut s);
    let bg = ids(&mut s)[0].clone();
    ok(&mut s, json!({"cmd":"draw_shape","layer":bg,"shape":"rect","x0":0,"y0":0,"x1":40,"y1":40,"color":[255,255,255,255],"filled":true}));
    let red = |points: serde_json::Value, extra: serde_json::Value| {
        let mut c = json!({"cmd":"paint_stroke","points":points,"size":8,"hardness":1.0,"color":[255,0,0,255]});
        c.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        c
    };
    // Going over the same place in one stroke never passes the opacity.
    ok(&mut s, red(json!([[10,10],[14,10],[10,10]]), json!({"opacity":0.5})));
    assert_eq!(pixel(&mut s, &dir, 10, 10), [255, 128, 128, 255]);
    ok(&mut s, json!({"cmd":"undo"}));
    // Flow builds up from one stroke to the next.
    for want in [128, 64] {
        ok(&mut s, red(json!([[10,10]]), json!({"flow":0.5})));
        assert_eq!(pixel(&mut s, &dir, 10, 10), [255, want, want, 255]);
    }
    // The corner of the square tip lies outside the round one.
    for (square, want) in [(false, 255), (true, 0)] {
        ok(&mut s, red(json!([[30,10]]), json!({"square":square})));
        assert_eq!(pixel(&mut s, &dir, 33, 13), [255, want, want, 255]);
    }
    // Full smoothing covers a tenth of the way to each new point.
    ok(&mut s, red(json!([[5,30],[35,30]]), json!({"smoothing":1.0})));
    assert_eq!(pixel(&mut s, &dir, 8, 30), [255, 0, 0, 255]);
    assert_eq!(pixel(&mut s, &dir, 30, 30), [255, 255, 255, 255]);
    assert!(err(&mut s, red(json!([]), json!({}))).contains("point"));
}

#[test]
fn box_text_wraps_inside_its_width() {
    let dir = temp("boxtext");
    let mut s = session(&dir);
    // Returns whether there is ink right of the box and on a second line.
    let mut ink = |extra: Value| {
        ok(&mut s, json!({"cmd":"create","name":"t","width":64,"height":64,"background":[255,255,255,255]}));
        let mut c = json!({"cmd":"add_text","text":"MM MM","x":0,"y":0,"size":16});
        c.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        ok(&mut s, c);
        let path = dir.join("text.png");
        ok(&mut s, json!({"cmd":"preview","path":path,"overwrite":true}));
        let picture = image::open(path).unwrap().to_luma8();
        let dark = |x0: u32, y0: u32| (y0..64).any(|y| (x0..64).any(|x| picture.get_pixel(x, y).0[0] < 128));
        (dark(32, 0), dark(0, 26))
    };
    assert_eq!(ink(json!({})), (true, false));
    assert_eq!(ink(json!({"box":[30,60]})), (false, true));
}

#[test]
fn minimum_keeps_roundness_or_squareness_and_takes_fractions() {
    let dir = temp("minimum-shaped");
    let mut s = session(&dir);
    new_doc(&mut s);
    let bg = ids(&mut s)[0].clone();
    ok(&mut s, json!({"cmd":"draw_shape","layer":bg,"shape":"rect","x0":10,"y0":10,"x1":10,"y1":10,"color":[0,0,0,255],"filled":true}));
    let run = |s: &mut Session, tenths: u32, round: bool| {
        ok(s, json!({"cmd":"apply_filter","layer":bg,"filter":{"MinimumShaped":[tenths,round]}}));
        let seen = (pixel(s, &dir, 11, 11)[0], pixel(s, &dir, 12, 10)[0]);
        ok(s, json!({"cmd":"undo"}));
        seen
    };
    assert_eq!(run(&mut s, 10, true), (255, 255));
    assert_eq!(run(&mut s, 10, false), (0, 255));
    // Half way between radius 1 and radius 2.
    assert_eq!(run(&mut s, 15, true).1, 128);
}

#[test]
fn a_gradient_fill_layer_follows_angle_and_reverse_and_covers_clear_pixels() {
    let dir = temp("gradfill");
    let mut s = session(&dir);
    doc_on(&mut s, [0, 0, 0, 0]);
    let fill = |reverse: bool| json!({"cmd":"add_adjustment","filter":{"GradientFill":[[0,0,0],[255,255,255],"linear",0,100,reverse]}});
    ok(&mut s, fill(false));
    assert_eq!(pixel(&mut s, &dir, 0, 10), [2, 2, 2, 255]);
    assert_eq!(pixel(&mut s, &dir, 63, 10), [253, 253, 253, 255]);
    ok(&mut s, json!({"cmd":"undo"}));
    ok(&mut s, fill(true));
    assert_eq!(pixel(&mut s, &dir, 0, 10), [253, 253, 253, 255]);
}

#[test]
fn fill_uses_opacity_blend_mode_and_preserve_transparency() {
    let dir = temp("editfill");
    let mut s = session(&dir);
    doc_on(&mut s, [200, 200, 200, 255]);
    let bg = ids(&mut s)[0].clone();
    ok(&mut s, json!({"cmd":"fill","layer":bg,"color":[0,0,0],"opacity":0.5}));
    assert_eq!(pixel(&mut s, &dir, 3, 3), [100, 100, 100, 255]);
    ok(&mut s, json!({"cmd":"undo"}));
    ok(&mut s, json!({"cmd":"fill","layer":bg,"color":[255,0,0],"mode":"Multiply"}));
    assert_eq!(pixel(&mut s, &dir, 3, 3), [200, 0, 0, 255]);
    let top = add(&mut s);
    ok(&mut s, json!({"cmd":"fill","layer":top,"color":[0,0,255],"preserve_transparency":true}));
    assert_eq!(pixel(&mut s, &dir, 3, 3), [200, 0, 0, 255]);
    ok(&mut s, json!({"cmd":"fill","layer":top,"color":[0,0,255]}));
    assert_eq!(pixel(&mut s, &dir, 3, 3), [0, 0, 255, 255]);
    err(&mut s, json!({"cmd":"fill","layer":top,"color":[0,0,0],"opacity":2.0}));
}

#[test]
fn photo_filter_tints_by_density_and_can_preserve_luminosity() {
    let dir = temp("photofilter");
    let mut s = session(&dir);
    new_doc(&mut s);
    let bg = ids(&mut s)[0].clone();
    ok(&mut s, json!({"cmd":"apply_filter","layer":bg,"filter":{"PhotoFilterColor":[[236,138,0],100,false]}}));
    assert_eq!(pixel(&mut s, &dir, 3, 3), [236, 138, 0, 255]);
    ok(&mut s, json!({"cmd":"undo"}));
    ok(&mut s, json!({"cmd":"draw_shape","layer":bg,"shape":"rect","x0":0,"y0":0,"x1":63,"y1":31,"color":[100,100,100,255],"filled":true}));
    ok(&mut s, json!({"cmd":"apply_filter","layer":bg,"filter":{"PhotoFilterColor":[[236,138,0],25,true]}}));
    let [r, g, b, _] = pixel(&mut s, &dir, 3, 3);
    let luma = 0.299 * f32::from(r) + 0.587 * f32::from(g) + 0.114 * f32::from(b);
    assert!((luma - 100.0).abs() <= 1.0 && r > b, "{r} {g} {b}");
    err(&mut s, json!({"cmd":"apply_filter","layer":bg,"filter":{"PhotoFilterColor":[[0,0,0],101,false]}}));
}

#[test]
fn guides_are_added_undone_cleared_and_saved() {
    let dir = temp("guides");
    let mut s = session(&dir);
    new_doc(&mut s);
    ok(&mut s, json!({"cmd":"add_guide","vertical":true,"position":10}));
    ok(&mut s, json!({"cmd":"add_guide","vertical":false,"position":32}));
    let both = json!([{"vertical":true,"position":10},{"vertical":false,"position":32}]);
    assert_eq!(ok(&mut s, json!({"cmd":"state"}))["guides"], both);
    err(&mut s, json!({"cmd":"add_guide","vertical":true,"position":65}));
    err(&mut s, json!({"cmd":"add_guide","vertical":false,"position":-1}));
    ok(&mut s, json!({"cmd":"clear_guides"}));
    assert_eq!(ok(&mut s, json!({"cmd":"state"}))["guides"], json!([]));
    ok(&mut s, json!({"cmd":"undo"}));
    assert_eq!(ok(&mut s, json!({"cmd":"state"}))["guides"], both);
    let id = ok(&mut s, json!({"cmd":"save"}))["project_id"].as_str().expect("save replies with project_id").to_string();
    let mut again = session(&dir);
    ok(&mut again, json!({"cmd":"open","project_id":id}));
    assert_eq!(ok(&mut again, json!({"cmd":"state"}))["guides"], both);
}

#[test]
fn resolution_is_set_checked_undone_and_saved() {
    let dir = temp("resolution");
    let mut s = session(&dir);
    new_doc(&mut s);
    assert_eq!(ok(&mut s, json!({"cmd":"state"}))["resolution"], json!(72.0));
    ok(&mut s, json!({"cmd":"set_resolution","ppi":300.0}));
    assert_eq!(ok(&mut s, json!({"cmd":"state"}))["resolution"], json!(300.0));
    err(&mut s, json!({"cmd":"set_resolution","ppi":0.5}));
    err(&mut s, json!({"cmd":"set_resolution","ppi":2401.0}));
    ok(&mut s, json!({"cmd":"undo"}));
    assert_eq!(ok(&mut s, json!({"cmd":"state"}))["resolution"], json!(72.0));
    ok(&mut s, json!({"cmd":"set_resolution","ppi":1.0}));
    ok(&mut s, json!({"cmd":"set_resolution","ppi":2400.0}));
    let id = ok(&mut s, json!({"cmd":"save"}))["project_id"].as_str().expect("save replies with project_id").to_string();
    let mut again = session(&dir);
    ok(&mut again, json!({"cmd":"open","project_id":id}));
    assert_eq!(ok(&mut again, json!({"cmd":"state"}))["resolution"], json!(2400.0));
}

#[test]
fn a_guide_is_moved_and_removed_by_index() {
    let dir = temp("guidemove");
    let mut s = session(&dir);
    new_doc(&mut s);
    ok(&mut s, json!({"cmd":"add_guide","vertical":true,"position":10}));
    ok(&mut s, json!({"cmd":"move_guide","index":0,"position":20}));
    assert_eq!(ok(&mut s, json!({"cmd":"state"}))["guides"], json!([{"vertical":true,"position":20}]));
    err(&mut s, json!({"cmd":"move_guide","index":0,"position":65}));
    err(&mut s, json!({"cmd":"move_guide","index":1,"position":5}));
    err(&mut s, json!({"cmd":"remove_guide","index":1}));
    ok(&mut s, json!({"cmd":"remove_guide","index":0}));
    assert_eq!(ok(&mut s, json!({"cmd":"state"}))["guides"], json!([]));
    ok(&mut s, json!({"cmd":"undo"}));
    assert_eq!(ok(&mut s, json!({"cmd":"state"}))["guides"], json!([{"vertical":true,"position":20}]));
}

#[test]
fn warp_moves_the_picture_along_its_mesh() {
    let dir = temp("warp");
    let mut s = session(&dir);
    // A red square from 16,16 to 48,48 on a layer of its own.
    let mut run = |shift: [f32; 2], name: &str| {
        ok(&mut s, json!({"cmd":"create","name":name,"width":64,"height":64,"background":[255,255,255,255]}));
        let layer = ok(&mut s, json!({"cmd":"add_layer"}))["id"].clone();
        ok(&mut s, json!({"cmd":"select_rect","x0":16,"y0":16,"x1":48,"y1":48}));
        ok(&mut s, json!({"cmd":"fill","layer":layer,"color":[255,0,0],"opacity":1.0,"preserve_transparency":false}));
        let points: Vec<[f32; 2]> = (0..16)
            .map(|i| [16.0 + 32.0 * (i % 4) as f32 / 3.0 + shift[0], 16.0 + 32.0 * (i / 4) as f32 / 3.0 + shift[1]])
            .collect();
        ok(&mut s, json!({"cmd":"warp","points":points}));
        let path = dir.join(format!("{name}.png"));
        ok(&mut s, json!({"cmd":"preview","path":path,"overwrite":true}));
        image::open(path).unwrap().to_rgb8()
    };
    let (red, white) = ([255, 0, 0], [255, 255, 255]);
    let still = run([0.0, 0.0], "still");
    assert_eq!([still.get_pixel(16, 16).0, still.get_pixel(47, 47).0, still.get_pixel(48, 48).0], [red, red, white]);
    let moved = run([10.0, 0.0], "moved");
    assert_eq!([moved.get_pixel(20, 30).0, moved.get_pixel(57, 30).0, moved.get_pixel(58, 30).0], [white, red, white]);
    assert!(err(&mut s, json!({"cmd":"warp","points":[[0,0]]})).contains("16"));
    let far = vec![[9000.0, 0.0]; 16];
    assert!(err(&mut s, json!({"cmd":"warp","points":far})).contains("8192"));
}

#[test]
fn a_pen_path_becomes_a_selection_with_straight_and_curved_sides() {
    let dir = temp("path");
    let mut s = session(&dir);
    ok(&mut s, json!({"cmd":"create","name":"p","width":64,"height":64,"background":[255,255,255,255]}));
    let layer = ok(&mut s, json!({"cmd":"add_layer"}))["id"].clone();
    assert!(err(&mut s, json!({"cmd":"path_to_selection"})).contains("path"));
    assert!(err(&mut s, json!({"cmd":"set_path","anchors":[{"point":[1,1]}]})).contains("2"));
    assert!(err(&mut s, json!({"cmd":"set_path","anchors":[{"point":[0,0]},{"point":[200000,0]}]})).contains("100000"));
    // A flat bottom at y 32 and a curve above it that peaks at y 14.
    ok(&mut s, json!({"cmd":"set_path","closed":true,"anchors":[
        {"point":[16,32],"out":[16,8]},
        {"point":[48,32],"in":[48,8]}]}));
    ok(&mut s, json!({"cmd":"path_to_selection"}));
    ok(&mut s, json!({"cmd":"fill","layer":layer,"color":[255,0,0]}));
    let path = dir.join("p.png");
    ok(&mut s, json!({"cmd":"preview","path":path,"overwrite":true}));
    let picture = image::open(path).unwrap().to_rgb8();
    let (red, white) = ([255, 0, 0], [255, 255, 255]);
    assert_eq!([(32, 20), (32, 30), (32, 12), (32, 36), (10, 30)].map(|(x, y)| picture.get_pixel(x, y).0), [red, red, white, white, white]);
    ok(&mut s, json!({"cmd":"clear_path"}));
    assert!(err(&mut s, json!({"cmd":"path_to_selection"})).contains("path"));
}

#[test]
fn a_timelapse_records_each_edit_and_exports_a_video() {
    let dir = temp("timelapse");
    let mut s = session(&dir);
    new_doc(&mut s);
    let layer = add(&mut s);
    let video = dir.join("t.mp4");
    assert!(err(&mut s, json!({"cmd":"export_timelapse","path":video})).contains("timelapse"));
    assert!(err(&mut s, json!({"cmd":"timelapse_pause"})).contains("timelapse"));
    ok(&mut s, json!({"cmd":"timelapse_start"}));
    for color in [[255, 0, 0], [0, 0, 255]] {
        ok(&mut s, json!({"cmd":"fill","layer":layer,"color":color}));
    }
    assert_eq!(ok(&mut s, json!({"cmd":"timelapse_pause"}))["frames"], 3);
    ok(&mut s, json!({"cmd":"fill","layer":layer,"color":[0,255,0]}));
    assert!(err(&mut s, json!({"cmd":"export_timelapse","path":video,"speed":0})).contains("Speed"));
    // White, red and blue, then the last one held for a second at 5 frames a second.
    assert_eq!(ok(&mut s, json!({"cmd":"export_timelapse","path":video,"speed":1}))["frames"], 3);
    let probe = Process::new("ffprobe")
        .args(["-v", "error", "-count_frames", "-show_entries", "stream=width,height,nb_read_frames", "-of", "csv=p=0"])
        .arg(&video).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&probe.stdout).trim(), "64,32,8");
    let last = dir.join("last.png");
    assert!(Process::new("ffmpeg").args(["-v", "error", "-sseof", "-0.2", "-i"]).arg(&video)
        .args(["-frames:v", "1"]).arg(&last).status().unwrap().success());
    let [r, g, b] = image::open(last).unwrap().to_rgb8().get_pixel(10, 10).0;
    assert!(r < 40 && g < 40 && b > 215, "{r} {g} {b}");
    assert!(err(&mut s, json!({"cmd":"export_timelapse","path":video})).contains("exists"));
    assert!(err(&mut s, json!({"cmd":"export_timelapse","path":dir.join("t.png")})).contains("mp4"));
}

#[test]
fn recording_a_frame_leaves_the_canvas_still_to_be_redrawn() {
    let dir = temp("timelapse_redraw");
    let mut s = session(&dir);
    new_doc(&mut s);
    let layer = add(&mut s);
    ok(&mut s, json!({"cmd":"timelapse_start"}));
    s.engine.active.as_mut().unwrap().sync_composite();
    ok(&mut s, json!({"cmd":"fill","layer":layer,"color":[255,0,0]}));
    ok(&mut s, json!({"cmd":"timelapse_pause"}));
    assert!(s.engine.active.as_mut().unwrap().sync_composite().is_some());
}

#[test]
fn camera_raw_changes_light_and_color_and_refuses_values_out_of_range() {
    let dir = temp("camera_raw");
    let mut s = session(&dir);
    // [temperature, tint, exposure, contrast, highlights, shadows, whites, blacks, vibrance, saturation]
    let raw = |layer: &str, v: [i16; 10]| {
        let mut all = v.to_vec();
        all.extend([0, 0]);
        json!({"cmd":"apply_filter","layer":layer,"filter":{"CameraRaw":all}})
    };
    doc_on(&mut s, [50, 50, 50, 255]);
    let bg = ids(&mut s)[0].clone();
    ok(&mut s, raw(&bg, [0; 10]));
    assert_eq!(pixel(&mut s, &dir, 1, 1), [50, 50, 50, 255]);
    ok(&mut s, raw(&bg, [0, 0, 100, 0, 0, 0, 0, 0, 0, 0]));
    assert_eq!(pixel(&mut s, &dir, 1, 1), [100, 100, 100, 255], "one stop doubles");
    ok(&mut s, raw(&bg, [100, 0, 0, 0, 0, 0, 0, 0, 0, 0]));
    assert_eq!(pixel(&mut s, &dir, 1, 1), [140, 100, 60, 255], "warmer");
    ok(&mut s, raw(&bg, [0, 0, 0, 0, 0, 0, 0, 0, 0, -100]));
    let [r, g, b, _] = pixel(&mut s, &dir, 1, 1);
    assert!(r == g && g == b, "no saturation leaves gray");
    assert!(err(&mut s, raw(&bg, [101, 0, 0, 0, 0, 0, 0, 0, 0, 0])).contains("out of range"));
    assert!(err(&mut s, raw(&bg, [0, 0, 501, 0, 0, 0, 0, 0, 0, 0])).contains("out of range"));
}

#[test]
fn camera_raw_detail_sharpens_edges_and_removes_specks() {
    let dir = temp("camera_detail");
    let mut s = session(&dir);
    let detail = |layer: &str, sharpening: i16, noise: i16| json!({"cmd":"apply_filter","layer":layer,"filter":{"CameraRaw":[0,0,0,0,0,0,0,0,0,0,sharpening,noise]}});
    let fill = |layer: &str, x0: u32, y0: u32, x1: u32, y1: u32, g: u8| json!({"cmd":"draw_shape","layer":layer,"shape":"rect","x0":x0,"y0":y0,"x1":x1,"y1":y1,"color":[g,g,g,255],"filled":true});
    doc_on(&mut s, [100, 100, 100, 255]);
    let bg = ids(&mut s)[0].clone();
    ok(&mut s, fill(&bg, 32, 0, 64, 32, 150));
    ok(&mut s, detail(&bg, 100, 0));
    assert!(pixel(&mut s, &dir, 31, 16)[0] < 100, "dark side of the edge gets darker");
    assert!(pixel(&mut s, &dir, 32, 16)[0] > 150, "light side gets lighter");
    assert_eq!(pixel(&mut s, &dir, 8, 16), [100, 100, 100, 255], "flat areas stay");
    ok(&mut s, json!({"cmd":"undo"}));
    ok(&mut s, fill(&bg, 10, 10, 11, 11, 0));
    assert_eq!(pixel(&mut s, &dir, 10, 10), [0, 0, 0, 255]);
    ok(&mut s, detail(&bg, 0, 100));
    assert_eq!(pixel(&mut s, &dir, 10, 10), [100, 100, 100, 255], "the speck is gone");
    assert!(err(&mut s, detail(&bg, 151, 0)).contains("out of range"));
    assert!(err(&mut s, detail(&bg, 0, -1)).contains("out of range"));
}

#[test]
fn minimum_and_high_pass_work_on_a_layer_mask() {
    let dir = temp("mask_filter");
    let mut s = session(&dir);
    let minimum = json!({"cmd":"filter_mask","filter":{"MinimumShaped":[10,false]}});
    doc_on(&mut s, [255, 255, 255, 255]);
    assert!(err(&mut s, minimum.clone()).contains("no mask"));
    ok(&mut s, json!({"cmd":"select_rect","x0":8,"y0":8,"x1":24,"y1":24}));
    ok(&mut s, json!({"cmd":"add_mask"}));
    assert_eq!(pixel(&mut s, &dir, 8, 16)[3], 255);
    ok(&mut s, minimum);
    assert_eq!(pixel(&mut s, &dir, 8, 16)[3], 0, "the shown area shrinks by a pixel");
    assert_eq!(pixel(&mut s, &dir, 16, 16)[3], 255);
    ok(&mut s, json!({"cmd":"undo"}));
    assert_eq!(pixel(&mut s, &dir, 8, 16)[3], 255);
    ok(&mut s, json!({"cmd":"filter_mask","filter":{"HighPass":2}}));
    assert_eq!(pixel(&mut s, &dir, 16, 16)[3], 128, "flat parts of a mask turn mid gray");
}

#[test]
fn quick_and_object_selection_find_the_shape_under_them() {
    let dir = temp("quick_select");
    let mut s = session(&dir);
    let bounds = |s: &mut Session| {
        let sel = ok(s, json!({"cmd":"state"}))["selection"].clone();
        ["x0", "y0", "x1", "y1"].map(|k| sel[k].as_i64().unwrap())
    };
    doc_on(&mut s, [255, 255, 255, 255]);
    let bg = ids(&mut s)[0].clone();
    ok(&mut s, red_box(&bg));
    // A drawn box includes its far corner, so it covers 4 to 20.
    assert_eq!(pixel(&mut s, &dir, 20, 10), [255, 0, 0, 255]);
    assert_eq!(pixel(&mut s, &dir, 21, 10), [255, 255, 255, 255]);
    ok(&mut s, json!({"cmd":"object_select","x0":0,"y0":0,"x1":30,"y1":30}));
    assert_eq!(bounds(&mut s), [4, 4, 21, 21]);
    ok(&mut s, json!({"cmd":"quick_select","points":[[10,10]],"radius":2}));
    assert_eq!(bounds(&mut s), [4, 4, 21, 21], "stays inside the red box");
    ok(&mut s, json!({"cmd":"quick_select","points":[[40,10]],"radius":2,"add":true}));
    assert_eq!(bounds(&mut s), [0, 0, 64, 32], "the white around it is added");
    assert!(err(&mut s, json!({"cmd":"quick_select","points":[],"radius":2})).contains("Nothing"));
    assert!(err(&mut s, json!({"cmd":"object_select","x0":5,"y0":5,"x1":5,"y1":9})).contains("empty"));
}

#[test]
fn a_jpeg_is_written_progressive_only_when_asked() {
    let dir = temp("progressive");
    let mut s = session(&dir);
    new_doc(&mut s);
    // SOF0 (FF C0) starts a baseline picture, SOF2 (FF C2) a progressive one.
    for (name, progressive, marker) in [("a.jpg", false, 0xC0u8), ("b.jpg", true, 0xC2u8)] {
        let path = dir.join(name);
        ok(&mut s, json!({"cmd":"export","path":path,"progressive":progressive}));
        let bytes = std::fs::read(&path).unwrap();
        assert!(bytes.windows(2).any(|w| w == [0xFF, marker]), "{name}");
        let read = image::open(&path).unwrap().to_rgb8();
        assert_eq!(read.dimensions(), (64, 32));
        assert!(read.get_pixel(5, 5).0.iter().all(|&v| v > 250));
    }
}

#[test]
fn color_lookup_maps_colors_through_a_cube_file() {
    let dir = temp("lut");
    let mut s = session(&dir);
    doc_on(&mut s, [200, 100, 0, 255]);
    // A two-step table that inverts; red changes fastest.
    let mut cube = String::from("TITLE \"invert\"\nLUT_3D_SIZE 2\n");
    for i in 0..8 {
        cube += &format!("{} {} {}\n", 1 - (i & 1), 1 - (i >> 1 & 1), 1 - (i >> 2 & 1));
    }
    let (good, bad) = (dir.join("invert.cube"), dir.join("bad.cube"));
    std::fs::write(&good, cube).unwrap();
    std::fs::write(&bad, "LUT_3D_SIZE 2\n0 0 0\n").unwrap();
    assert!(err(&mut s, json!({"cmd":"color_lookup","path":bad})).contains("complete"));
    ok(&mut s, json!({"cmd":"color_lookup","path":good}));
    assert_eq!(pixel(&mut s, &dir, 1, 1), [55, 155, 255, 255]);
    ok(&mut s, json!({"cmd":"undo"}));
    assert_eq!(pixel(&mut s, &dir, 1, 1), [200, 100, 0, 255]);
}

#[test]
fn perspective_crop_makes_the_marked_area_the_canvas() {
    let dir = temp("perspective");
    let mut s = session(&dir);
    doc_on(&mut s, [255, 255, 255, 255]);
    let bg = ids(&mut s)[0].clone();
    ok(&mut s, red_box(&bg));
    let crop = |c: [[i32; 2]; 4]| json!({"cmd":"perspective_crop","corners":c});
    assert!(err(&mut s, crop([[4, 4], [20, 20], [20, 4], [4, 20]])).contains("corners"));
    ok(&mut s, crop([[4, 4], [20, 4], [20, 20], [4, 20]]));
    let size = ok(&mut s, json!({"cmd":"preview","path":dir.join("c.png")}));
    assert_eq!([&size["width"], &size["height"]], [16, 16]);
    assert_eq!(pixel(&mut s, &dir, 0, 0), [255, 0, 0, 255]);
    assert_eq!(pixel(&mut s, &dir, 15, 15), [255, 0, 0, 255]);
    ok(&mut s, json!({"cmd":"undo"}));
    // A slanted area takes the length of its longest sides.
    ok(&mut s, crop([[10, 0], [30, 0], [40, 30], [0, 30]]));
    let size = ok(&mut s, json!({"cmd":"preview","path":dir.join("d.png")}));
    assert_eq!([&size["width"], &size["height"]], [40, 32]);
}

#[test]
fn a_selection_becomes_a_pattern_that_fills_the_layer() {
    let dir = temp("pattern");
    let mut s = session(&dir);
    doc_on(&mut s, [255, 255, 255, 255]);
    let bg = ids(&mut s)[0].clone();
    // The left half of a 4 by 4 tile is red.
    ok(&mut s, json!({"cmd":"draw_shape","layer":bg,"shape":"rect","x0":0,"y0":0,"x1":1,"y1":3,"color":[255,0,0,255],"filled":true}));
    ok(&mut s, json!({"cmd":"select_rect","x0":0,"y0":0,"x1":4,"y1":4}));
    ok(&mut s, json!({"cmd":"define_pattern"}));
    ok(&mut s, json!({"cmd":"select_rect","x0":0,"y0":0,"x1":64,"y1":32}));
    ok(&mut s, json!({"cmd":"fill_pattern"}));
    assert_eq!(pixel(&mut s, &dir, 4, 0), [255, 0, 0, 255]);
    assert_eq!(pixel(&mut s, &dir, 6, 0), [255, 255, 255, 255]);
    assert_eq!(pixel(&mut s, &dir, 9, 30), [255, 0, 0, 255]);
    ok(&mut s, json!({"cmd":"undo"}));
    assert_eq!(pixel(&mut s, &dir, 4, 0), [255, 255, 255, 255]);
}

#[test]
fn auto_black_and_white_keeps_each_color_at_its_own_brightness() {
    let dir = temp("auto_bw");
    let mut s = session(&dir);
    doc_on(&mut s, [255, 0, 0, 255]);
    ok(&mut s, json!({"cmd":"auto_black_white"}));
    let [r, g, b, _] = pixel(&mut s, &dir, 1, 1);
    assert!(r == g && g == b);
    // Pure red has a brightness of 30 percent.
    assert!((74..=80).contains(&r), "{r}");
}

#[test]
fn pdfs_are_written_from_the_document_and_from_a_folder() {
    let dir = temp("pdf");
    let mut s = session(&dir);
    new_doc(&mut s);
    let one = dir.join("one.pdf");
    ok(&mut s, json!({"cmd":"export_pdf","path":one}));
    let text = String::from_utf8_lossy(&std::fs::read(&one).unwrap()).into_owned();
    assert!(text.starts_with("%PDF-1.") && text.trim_end().ends_with("%%EOF"));
    // 64 by 32 pixels at 72 per inch is 64 by 32 points.
    assert!(text.contains("/Count 1") && text.contains("/MediaBox [0 0 64.00 32.00]"));
    assert!(err(&mut s, json!({"cmd":"export_pdf","path":one})).contains("exists"));
    let pictures = dir.join("pictures");
    std::fs::create_dir(&pictures).unwrap();
    for name in ["a.png", "b.png"] {
        ok(&mut s, json!({"cmd":"export","path":pictures.join(name)}));
    }
    let two = dir.join("two.pdf");
    ok(&mut s, json!({"cmd":"pdf_presentation","from":pictures,"path":two}));
    assert!(String::from_utf8_lossy(&std::fs::read(&two).unwrap()).contains("/Count 2"));
}

#[test]
fn the_image_processor_converts_and_shrinks_without_overwriting() {
    let dir = temp("processor");
    let mut s = session(&dir);
    new_doc(&mut s);
    let (from, to) = (dir.join("from"), dir.join("to"));
    std::fs::create_dir(&from).unwrap();
    ok(&mut s, json!({"cmd":"export","path":from.join("a.png")}));
    std::fs::write(from.join("notes.txt"), "not a picture").unwrap();
    let run = json!({"cmd":"process_images","from":from,"to":to,"format":"jpg","max_side":16});
    ok(&mut s, run.clone());
    let made = image::open(to.join("a.jpg")).unwrap();
    assert_eq!((made.width(), made.height()), (16, 8));
    assert_eq!(std::fs::read_dir(&to).unwrap().count(), 1);
    std::fs::write(to.join("a.jpg"), "keep me").unwrap();
    ok(&mut s, run);
    assert_eq!(std::fs::read_to_string(to.join("a.jpg")).unwrap(), "keep me");
}

#[test]
fn slices_are_exported_as_separate_pictures() {
    let dir = temp("slices");
    let mut s = session(&dir);
    doc_on(&mut s, [255, 0, 0, 255]);
    let out = dir.join("out");
    let export = json!({"cmd":"export_slices","to":out});
    assert!(err(&mut s, export.clone()).contains("no slices"));
    ok(&mut s, json!({"cmd":"add_slice","x0":0,"y0":0,"x1":10,"y1":20}));
    ok(&mut s, json!({"cmd":"add_slice","x0":60,"y0":30,"x1":200,"y1":200}));
    ok(&mut s, export.clone());
    let size = |n: &str| image::open(out.join(n)).unwrap().to_rgba8().dimensions();
    let mut names: Vec<_> = std::fs::read_dir(&out).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    names.sort();
    assert_eq!(names.len(), 2);
    assert_eq!(size(&names[0]), (10, 20));
    assert_eq!(size(&names[1]), (4, 2), "trimmed to the canvas");
    assert!(err(&mut s, export).contains("exists"));
    ok(&mut s, json!({"cmd":"clear_slices"}));
    assert!(err(&mut s, json!({"cmd":"export_slices","to":dir.join("none")})).contains("no slices"));
}

#[test]
fn liquify_brushes_move_pixels_and_respect_frozen_areas() {
    let dir = temp("liquify");
    let mut s = session(&dir);
    doc_on(&mut s, [255, 255, 255, 255]);
    let bg = ids(&mut s)[0].clone();
    // Black on the left of x = 32, white on the right.
    ok(&mut s, json!({"cmd":"draw_shape","layer":bg,"shape":"rect","x0":0,"y0":0,"x1":31,"y1":31,"color":[0,0,0,255],"filled":true}));
    let stroke = |tool: &str, points: Value| json!({"tool":tool,"points":points,"radius":10,"pressure":100});
    let liquify = |strokes: Vec<Value>| json!({"cmd":"liquify","strokes":strokes});
    let push = stroke("forward", json!([[28, 16], [36, 16]]));
    ok(&mut s, liquify(vec![push.clone()]));
    assert!(pixel(&mut s, &dir, 34, 16)[0] < 100, "black is pushed to the right");
    assert_eq!(pixel(&mut s, &dir, 50, 2), [255, 255, 255, 255]);
    ok(&mut s, json!({"cmd":"undo"}));
    assert_eq!(pixel(&mut s, &dir, 34, 16), [255, 255, 255, 255]);
    ok(&mut s, liquify(vec![stroke("freeze", json!([[34, 16]])), push.clone()]));
    assert_eq!(pixel(&mut s, &dir, 34, 16), [255, 255, 255, 255], "frozen pixels stay");
    ok(&mut s, json!({"cmd":"undo"}));
    let mut back = vec![push];
    back.extend(std::iter::repeat_n(stroke("reconstruct", json!([[34, 16]])), 12));
    ok(&mut s, liquify(back));
    assert!(pixel(&mut s, &dir, 34, 16)[0] > 240, "reconstruct brings it back");
    ok(&mut s, json!({"cmd":"undo"}));
    // Bloat pushes the edge away from the middle of the brush, Pucker pulls it in.
    ok(&mut s, liquify(vec![stroke("bloat", json!([[27, 16]]))]));
    assert!(pixel(&mut s, &dir, 32, 16)[0] < 100);
    ok(&mut s, json!({"cmd":"undo"}));
    ok(&mut s, liquify(vec![stroke("pucker", json!([[27, 16]]))]));
    assert!(pixel(&mut s, &dir, 31, 16)[0] > 150);
    assert!(err(&mut s, liquify(vec![])).contains("stroke"));
}

#[test]
fn puppet_warp_moves_what_is_under_a_pin_and_holds_the_other_pins() {
    let dir = temp("puppet");
    let mut s = session(&dir);
    doc_on(&mut s, [255, 255, 255, 255]);
    let bg = ids(&mut s)[0].clone();
    ok(&mut s, json!({"cmd":"draw_shape","layer":bg,"shape":"rect","x0":14,"y0":14,"x1":18,"y1":18,"color":[255,0,0,255],"filled":true}));
    let puppet = |pins: Value| json!({"cmd":"puppet_warp","pins":pins});
    // Like Warp, it leaves the locked Background alone until it is unlocked.
    assert!(err(&mut s, puppet(json!([[[1, 1], [2, 2]]]))).contains("locked"));
    ok(&mut s, json!({"cmd":"set_locked","layer":bg,"locked":false}));
    // Each pin is where it was put and where it was dragged to.
    ok(&mut s, puppet(json!([[[16.5, 16.5], [24.5, 16.5]], [[56.5, 16.5], [56.5, 16.5]]])));
    assert_eq!(pixel(&mut s, &dir, 24, 16), [255, 0, 0, 255], "the red square follows its pin");
    assert_eq!(pixel(&mut s, &dir, 16, 16), [255, 255, 255, 255]);
    assert_eq!(pixel(&mut s, &dir, 56, 16), [255, 255, 255, 255]);
    ok(&mut s, json!({"cmd":"undo"}));
    assert_eq!(pixel(&mut s, &dir, 16, 16), [255, 0, 0, 255]);
    // A single pin slides the whole layer.
    ok(&mut s, puppet(json!([[[16.5, 16.5], [26.5, 16.5]]])));
    assert_eq!(pixel(&mut s, &dir, 26, 16), [255, 0, 0, 255]);
    assert_eq!(pixel(&mut s, &dir, 4, 4)[3], 0, "nothing comes in from outside");
    assert!(err(&mut s, puppet(json!([]))).contains("pin"));
}

#[test]
fn a_recorded_action_repeats_its_steps_on_another_document() {
    let dir = temp("actions");
    let mut s = session(&dir);
    let invert = |layer: &str, kind: &str| json!({"cmd":kind,"layer":layer,"filter":"Invert"});
    doc_on(&mut s, [50, 50, 50, 255]);
    let bg = ids(&mut s)[0].clone();
    ok(&mut s, json!({"cmd":"action_record"}));
    assert!(err(&mut s, json!({"cmd":"action_record"})).contains("already"));
    ok(&mut s, invert(&bg, "apply_filter"));
    // An adjustment layer also adds a layer inside; that is still one step.
    ok(&mut s, json!({"cmd":"add_adjustment","filter":"Invert"}));
    ok(&mut s, json!({"cmd":"action_stop","name":"twice"}));
    ok(&mut s, invert(&bg, "apply_filter"));
    doc_on(&mut s, [10, 10, 10, 255]);
    ok(&mut s, json!({"cmd":"action_play","name":"twice"}));
    assert_eq!(ids(&mut s).len(), 2, "one adjustment layer and nothing else");
    // Inverted by the filter, then shown inverted again by the adjustment.
    assert_eq!(pixel(&mut s, &dir, 1, 1), [10, 10, 10, 255]);
    ok(&mut s, json!({"cmd":"undo"}));
    assert_eq!(pixel(&mut s, &dir, 1, 1), [245, 245, 245, 255]);
    assert!(err(&mut s, json!({"cmd":"action_play","name":"missing"})).contains("no action"));
}

#[test]
fn a_saved_action_is_still_there_in_a_new_session() {
    let dir = temp("actions_saved");
    let mut s = session(&dir);
    doc_on(&mut s, [50, 50, 50, 255]);
    let bg = ids(&mut s)[0].clone();
    ok(&mut s, json!({"cmd":"action_record"}));
    ok(&mut s, json!({"cmd":"apply_filter","layer":bg,"filter":"Invert"}));
    ok(&mut s, json!({"cmd":"action_stop","name":"kept"}));
    drop(s);
    let mut s = session(&dir);
    doc_on(&mut s, [10, 10, 10, 255]);
    ok(&mut s, json!({"cmd":"action_play","name":"kept"}));
    assert_eq!(pixel(&mut s, &dir, 1, 1), [245, 245, 245, 255]);
}

fn ramp(stops: &[[u8; 5]], dither: bool) -> serde_json::Value {
    let mut all = [[0u8; 5]; 8];
    all[..stops.len()].copy_from_slice(stops);
    json!({"cmd":"add_adjustment","filter":{"GradientRamp":{"stops":all,"count":stops.len(),"style":"linear","angle":0,"scale":100,"reverse":false,"dither":dither}}})
}

#[test]
fn a_gradient_ramp_blends_through_every_stop() {
    let dir = temp("ramp");
    let mut s = session(&dir);
    doc_on(&mut s, [0, 0, 0, 0]);
    ok(&mut s, ramp(&[[0, 0, 0, 0, 100], [50, 255, 0, 0, 100], [100, 255, 255, 255, 100]], false));
    assert_eq!(pixel(&mut s, &dir, 0, 10), [4, 0, 0, 255]);
    assert_eq!(pixel(&mut s, &dir, 15, 10), [124, 0, 0, 255]);
    assert_eq!(pixel(&mut s, &dir, 47, 10), [255, 124, 124, 255]);
}

#[test]
fn a_gradient_ramp_with_fading_opacity_lets_the_layer_below_show() {
    let dir = temp("rampfade");
    let mut s = session(&dir);
    doc_on(&mut s, [255, 255, 255, 255]);
    ok(&mut s, ramp(&[[0, 0, 0, 0, 100], [100, 0, 0, 0, 0]], false));
    assert_eq!(pixel(&mut s, &dir, 15, 10), [62, 62, 62, 255]);
}

#[test]
fn gradient_dither_moves_a_value_by_one_level_at_most() {
    let dir = temp("rampdither");
    let mut s = session(&dir);
    doc_on(&mut s, [0, 0, 0, 0]);
    let stops = [[0, 0, 0, 0, 100], [100, 4, 4, 4, 100]];
    let row = |s: &mut Session, dither: bool| {
        ok(s, ramp(&stops, dither));
        let seen: Vec<u8> = (0..64).map(|x| pixel(s, &dir, x, 10)[0]).collect();
        ok(s, json!({"cmd":"undo"}));
        seen
    };
    let (plain, dithered) = (row(&mut s, false), row(&mut s, true));
    assert_ne!(plain, dithered);
    assert!(plain.iter().zip(&dithered).all(|(a, b)| a.abs_diff(*b) <= 1));
}

#[test]
fn a_gradient_ramp_with_bad_stops_is_refused() {
    let dir = temp("rampbad");
    let mut s = session(&dir);
    doc_on(&mut s, [0, 0, 0, 0]);
    let one = ramp(&[[0, 0, 0, 0, 100]], false);
    let far = ramp(&[[0, 0, 0, 0, 100], [101, 0, 0, 0, 100]], false);
    let loud = ramp(&[[0, 0, 0, 0, 101], [100, 0, 0, 0, 100]], false);
    for bad in [one, far, loud] {
        err(&mut s, bad);
    }
}

#[test]
fn convert_to_grayscale_changes_every_layer_and_undoes_in_one_step() {
    let dir = temp("gray");
    let mut s = session(&dir);
    doc_on(&mut s, [255, 0, 0, 255]);
    let top = add(&mut s);
    ok(&mut s, json!({"cmd":"fill","layer":top,"color":[0,255,0],"opacity":0.5}));
    let before = pixel(&mut s, &dir, 3, 3);
    ok(&mut s, json!({"cmd":"grayscale"}));
    // Luma of red is 76 and of green 150; half of each is 113.
    assert_eq!(pixel(&mut s, &dir, 3, 3), [113, 113, 113, 255]);
    ok(&mut s, json!({"cmd":"undo"}));
    assert_eq!(pixel(&mut s, &dir, 3, 3), before);
}

#[test]
fn convert_to_grayscale_is_refused_with_an_adjustment_layer() {
    let dir = temp("grayadj");
    let mut s = session(&dir);
    doc_on(&mut s, [255, 0, 0, 255]);
    ok(&mut s, json!({"cmd":"add_adjustment","filter":{"PhotoFilter":25}}));
    let before = pixel(&mut s, &dir, 3, 3);
    err(&mut s, json!({"cmd":"grayscale"}));
    assert_eq!(pixel(&mut s, &dir, 3, 3), before);
}

/// A red layer on a clear 64x32 canvas with the box 10..20 x 5..25 selected.
fn red_selected(name: &str) -> (std::path::PathBuf, Session) {
    let dir = temp(name);
    let mut s = session(&dir);
    doc_on(&mut s, [0, 0, 0, 0]);
    let top = add(&mut s);
    ok(&mut s, json!({"cmd":"fill","layer":top,"color":[255,0,0]}));
    ok(&mut s, json!({"cmd":"select_rect","x0":10,"y0":5,"x1":20,"y1":25}));
    (dir, s)
}

fn refine(smooth: u32, feather: u32, contrast: u32, shift: i32) -> Value {
    json!({"cmd":"select_and_mask","smooth":smooth,"feather":feather,"contrast":contrast,"shift":shift,"to_mask":true})
}

#[test]
fn select_and_mask_shifts_the_edge_by_whole_pixels() {
    let (dir, mut s) = red_selected("shift");
    ok(&mut s, refine(0, 0, 0, 2));
    assert_eq!((pixel(&mut s, &dir, 8, 10)[3], pixel(&mut s, &dir, 7, 10)[3]), (255, 0));
    ok(&mut s, json!({"cmd":"undo"}));
    ok(&mut s, json!({"cmd":"select_rect","x0":10,"y0":5,"x1":20,"y1":25}));
    ok(&mut s, refine(0, 0, 0, -2));
    assert_eq!((pixel(&mut s, &dir, 12, 10)[3], pixel(&mut s, &dir, 11, 10)[3]), (255, 0));
}

#[test]
fn select_and_mask_feathers_and_full_contrast_hardens_again() {
    let (dir, mut s) = red_selected("feather");
    ok(&mut s, refine(0, 4, 0, 0));
    let edge = pixel(&mut s, &dir, 10, 15)[3];
    assert!(edge > 0 && edge < 255, "{edge}");
    // The same mask is the source now that the selection was used up.
    ok(&mut s, refine(0, 0, 100, 0));
    for x in 5..25 {
        assert!(matches!(pixel(&mut s, &dir, x, 15)[3], 0 | 255));
    }
}

#[test]
fn select_and_mask_smooth_rounds_a_corner() {
    let (dir, mut s) = red_selected("smooth");
    ok(&mut s, refine(3, 0, 0, 0));
    assert_eq!((pixel(&mut s, &dir, 10, 5)[3], pixel(&mut s, &dir, 15, 15)[3]), (0, 255));
}

#[test]
fn select_and_mask_refuses_bad_values_and_nothing_to_refine() {
    let (_, mut s) = red_selected("refinebad");
    err(&mut s, refine(0, 0, 101, 0));
    err(&mut s, refine(0, 0, 0, 51));
    let dir = temp("refinenone");
    let mut s = session(&dir);
    doc_on(&mut s, [0, 0, 0, 0]);
    err(&mut s, refine(0, 0, 0, 0));
}

#[test]
fn color_range_masks_everything_but_the_chosen_color() {
    let dir = temp("range");
    let mut s = session(&dir);
    doc_on(&mut s, [255, 255, 255, 255]);
    let top = add(&mut s);
    ok(&mut s, json!({"cmd":"fill","layer":top,"color":[0,255,0]}));
    ok(&mut s, json!({"cmd":"select_rect","x0":10,"y0":5,"x1":20,"y1":25}));
    ok(&mut s, json!({"cmd":"fill","layer":top,"color":[255,0,0]}));
    err(&mut s, json!({"cmd":"color_range","color":[0,0,255],"fuzziness":10,"to_mask":true}));
    err(&mut s, json!({"cmd":"color_range","color":[255,0,0],"fuzziness":201,"to_mask":true}));
    ok(&mut s, json!({"cmd":"color_range","color":[255,0,0],"fuzziness":40,"to_mask":true}));
    assert_eq!(pixel(&mut s, &dir, 15, 10), [255, 0, 0, 255]);
    // The green is hidden, so the white below shows.
    assert_eq!(pixel(&mut s, &dir, 30, 10), [255, 255, 255, 255]);
}

/// White Background, a red box 10..30 x 5..25 on a middle layer, an empty top layer active.
fn box_under_an_empty_layer(name: &str) -> (std::path::PathBuf, Session, String) {
    let dir = temp(name);
    let mut s = session(&dir);
    doc_on(&mut s, [255, 255, 255, 255]);
    let middle = add(&mut s);
    ok(&mut s, json!({"cmd":"select_rect","x0":10,"y0":5,"x1":30,"y1":25}));
    ok(&mut s, json!({"cmd":"fill","layer":middle,"color":[255,0,0]}));
    let top = add(&mut s);
    (dir, s, top)
}

#[test]
fn quick_select_can_sample_all_layers() {
    let (dir, mut s, top) = box_under_an_empty_layer("sampleall");
    ok(&mut s, json!({"cmd":"quick_select","points":[[20.0,15.0]],"radius":2.0,"sample_all":true}));
    ok(&mut s, json!({"cmd":"fill","layer":top,"color":[0,0,255]}));
    assert_eq!(pixel(&mut s, &dir, 20, 15), [0, 0, 255, 255]);
    assert_eq!(pixel(&mut s, &dir, 40, 15), [255, 255, 255, 255]);
}

#[test]
fn quick_select_enhance_edge_rounds_the_corners() {
    let (dir, mut s, top) = box_under_an_empty_layer("enhance");
    ok(&mut s, json!({"cmd":"quick_select","points":[[20.0,15.0]],"radius":2.0,"sample_all":true,"enhance_edge":true}));
    ok(&mut s, json!({"cmd":"fill","layer":top,"color":[0,0,255]}));
    assert_eq!(pixel(&mut s, &dir, 20, 15), [0, 0, 255, 255]);
    let corner = pixel(&mut s, &dir, 10, 5);
    assert!(corner[2] < 128, "{corner:?}");
}

#[test]
fn an_action_repeats_selections_color_range_and_select_and_mask() {
    let dir = temp("actsel");
    let mut s = session(&dir);
    doc_on(&mut s, [255, 0, 0, 255]);
    ok(&mut s, json!({"cmd":"action_record"}));
    ok(&mut s, json!({"cmd":"select_rect","x0":10,"y0":5,"x1":20,"y1":25}));
    ok(&mut s, json!({"cmd":"invert_selection"}));
    ok(&mut s, json!({"cmd":"select_and_mask","smooth":0,"feather":0,"contrast":0,"shift":0,"to_mask":true}));
    ok(&mut s, json!({"cmd":"action_stop","name":"hole"}));
    doc_on(&mut s, [0, 255, 0, 255]);
    ok(&mut s, json!({"cmd":"action_play","name":"hole"}));
    assert_eq!((pixel(&mut s, &dir, 15, 10)[3], pixel(&mut s, &dir, 40, 10)[3]), (0, 255));
}

fn grade(curve: [i16; 4], band: usize, values: [i16; 3]) -> Value {
    let mut mixer = [[0i16; 3]; 8];
    mixer[band] = values;
    json!({"cmd":"apply_filter","filter":{"CameraRawMix":[curve, mixer]}})
}

fn graded(name: &str, color: [u8; 4], curve: [i16; 4], band: usize, values: [i16; 3]) -> [u8; 4] {
    let dir = temp(name);
    let mut s = session(&dir);
    doc_on(&mut s, color);
    let mut cmd = grade(curve, band, values);
    cmd["layer"] = json!(ids(&mut s)[0]);
    ok(&mut s, cmd);
    pixel(&mut s, &dir, 3, 3)
}

#[test]
fn the_color_mixer_changes_only_its_own_color() {
    let red = [255, 0, 0, 255];
    assert_eq!(graded("mixsat", red, [0; 4], 0, [0, -100, 0]), [128, 128, 128, 255]);
    assert_eq!(graded("mixhue", red, [0; 4], 0, [100, 0, 0]), [255, 128, 0, 255]);
    assert_eq!(graded("mixlum", [0, 0, 255, 255], [0; 4], 5, [0, 0, -100]), [0, 0, 128, 255]);
    assert_eq!(graded("mixother", [0, 255, 0, 255], [0; 4], 0, [0, -100, 0]), [0, 255, 0, 255]);
}

#[test]
fn the_parametric_curve_lifts_its_own_tones() {
    // Darks are centered on 96 and reach 64 either way; 100 lifts the center by 48.
    assert_eq!(graded("curvedark", [96, 96, 96, 255], [0, 100, 0, 0], 0, [0; 3]), [144, 144, 144, 255]);
    assert_eq!(graded("curvehigh", [224, 224, 224, 255], [0, 100, 0, 0], 0, [0; 3]), [224, 224, 224, 255]);
}

/// A box of gray `level` at 10..20 x 5..25 on black, then the glow.
fn glowing(name: &str, level: u8, glow: [i16; 6]) -> (std::path::PathBuf, Session) {
    let dir = temp(name);
    let mut s = session(&dir);
    doc_on(&mut s, [0, 0, 0, 255]);
    let layer = ids(&mut s)[0].clone();
    ok(&mut s, json!({"cmd":"select_rect","x0":10,"y0":5,"x1":20,"y1":25}));
    ok(&mut s, json!({"cmd":"fill","layer":layer,"color":[level,level,level]}));
    ok(&mut s, json!({"cmd":"deselect"}));
    ok(&mut s, json!({"cmd":"apply_filter","layer":layer,"filter":{"CameraRawGlow":glow}}));
    (dir, s)
}

// amount, range, spread, warmth, direction, motion
#[test]
fn bloom_spreads_light_all_round_and_motion_only_along_its_direction() {
    let (dir, mut s) = glowing("bloom", 255, [100, 10, 20, 0, 0, 0]);
    assert!(pixel(&mut s, &dir, 23, 15)[0] > 0);
    assert!(pixel(&mut s, &dir, 15, 2)[0] > 0);
    assert_eq!(pixel(&mut s, &dir, 60, 15)[0], 0);
    let (dir, mut s) = glowing("motion", 255, [100, 10, 20, 0, 0, 1]);
    assert!(pixel(&mut s, &dir, 23, 15)[0] > 0);
    assert_eq!(pixel(&mut s, &dir, 15, 2)[0], 0);
}

#[test]
fn glow_takes_only_light_inside_its_range_and_can_be_warm() {
    let (dir, mut s) = glowing("glowdim", 128, [100, 10, 20, 0, 0, 0]);
    assert_eq!(pixel(&mut s, &dir, 23, 15)[0], 0);
    let (dir, mut s) = glowing("glowwarm", 255, [100, 10, 20, 100, 0, 0]);
    let p = pixel(&mut s, &dir, 23, 15);
    assert!(p[0] > p[2], "{p:?}");
    let (dir, mut s) = glowing("glowoff", 255, [0, 10, 20, 0, 0, 0]);
    assert_eq!(pixel(&mut s, &dir, 23, 15)[0], 0);
    let layer = ids(&mut s)[0].clone();
    err(&mut s, json!({"cmd":"apply_filter","layer":layer,"filter":{"CameraRawGlow":[101,10,20,0,0,0]}}));
}

// shape, x0, y0, x1, y1, feather, invert, exposure, contrast, temperature, saturation
fn masked(name: &str, mask: [i16; 11]) -> (std::path::PathBuf, Session) {
    let dir = temp(name);
    let mut s = session(&dir);
    doc_on(&mut s, [100, 100, 100, 255]);
    let layer = ids(&mut s)[0].clone();
    ok(&mut s, json!({"cmd":"apply_filter","layer":layer,"filter":{"CameraRawMask":mask}}));
    (dir, s)
}

#[test]
fn a_linear_mask_is_full_before_its_start_and_gone_after_its_end() {
    let (dir, mut s) = masked("masklin", [0, 25, 50, 75, 50, 0, 0, 100, 0, 0, 0]);
    let full = pixel(&mut s, &dir, 2, 16)[0];
    assert!(full > 140, "{full}");
    assert_eq!(pixel(&mut s, &dir, 14, 2)[0], full);
    let middle = pixel(&mut s, &dir, 32, 16)[0];
    assert!(middle > 100 && middle < full, "{middle}");
    assert_eq!(pixel(&mut s, &dir, 60, 16), [100, 100, 100, 255]);
}

#[test]
fn a_radial_mask_changes_its_inside_or_when_inverted_its_outside() {
    let (dir, mut s) = masked("maskrad", [1, 25, 25, 75, 75, 0, 0, 100, 0, 0, 0]);
    assert!(pixel(&mut s, &dir, 32, 16)[0] > 140);
    assert_eq!(pixel(&mut s, &dir, 2, 2)[0], 100);
    let (dir, mut s) = masked("maskradout", [1, 25, 25, 75, 75, 0, 1, 100, 0, 0, 0]);
    assert_eq!(pixel(&mut s, &dir, 32, 16)[0], 100);
    assert!(pixel(&mut s, &dir, 2, 2)[0] > 140);
}

#[test]
fn a_mask_with_no_size_or_a_value_out_of_range_is_refused() {
    let (_dir, mut s) = masked("maskbad", [0, 0, 0, 100, 0, 0, 0, 0, 0, 0, 0]);
    let layer = ids(&mut s)[0].clone();
    for bad in [[0, 50, 50, 50, 50, 0, 0, 100, 0, 0, 0], [1, 25, 25, 25, 75, 0, 0, 100, 0, 0, 0], [2, 0, 0, 100, 100, 0, 0, 0, 0, 0, 0], [0, 0, 0, 101, 0, 0, 0, 0, 0, 0, 0]] {
        err(&mut s, json!({"cmd":"apply_filter","layer":layer,"filter":{"CameraRawMask":bad}}));
    }
}

/// Black, mid gray and white, then the range mask: low, high, feather, invert,
/// exposure, contrast, temperature, saturation.
fn ranged(name: &str, color: u8, mask: [i16; 8]) -> u8 {
    let dir = temp(name);
    let mut s = session(&dir);
    doc_on(&mut s, [color, color, color, 255]);
    let layer = ids(&mut s)[0].clone();
    ok(&mut s, json!({"cmd":"apply_filter","layer":layer,"filter":{"CameraRawRange":mask}}));
    pixel(&mut s, &dir, 3, 3)[0]
}

#[test]
fn a_range_mask_changes_only_tones_inside_its_range() {
    let mask = [30, 60, 0, 0, 100, 0, 0, 0];
    assert!(ranged("rangein", 100, mask) > 140);
    assert_eq!(ranged("rangelow", 40, mask), 40);
    assert_eq!(ranged("rangehigh", 200, mask), 200);
    assert!(ranged("rangeinv", 40, [30, 60, 0, 1, 100, 0, 0, 0]) > 55);
    // 200 is 78%: a feather of 40 reaches 18 points past the top of the range.
    let soft = ranged("rangesoft", 200, [30, 60, 40, 0, 100, 0, 0, 0]);
    assert!(soft > 200 && soft < 255, "{soft}");
}

#[test]
fn a_range_mask_with_its_ends_crossed_is_refused() {
    let dir = temp("rangebad");
    let mut s = session(&dir);
    doc_on(&mut s, [100, 100, 100, 255]);
    let layer = ids(&mut s)[0].clone();
    err(&mut s, json!({"cmd":"apply_filter","layer":layer,"filter":{"CameraRawRange":[60,30,0,0,100,0,0,0]}}));
}

/// A flat color, then the color mask: red, green, blue, range, invert,
/// exposure, contrast, temperature, saturation.
fn colored(name: &str, color: [u8; 3], mask: [i16; 9]) -> u8 {
    let dir = temp(name);
    let mut s = session(&dir);
    doc_on(&mut s, [color[0], color[1], color[2], 255]);
    let layer = ids(&mut s)[0].clone();
    ok(&mut s, json!({"cmd":"apply_filter","layer":layer,"filter":{"CameraRawColor":mask}}));
    pixel(&mut s, &dir, 3, 3)[0]
}

#[test]
fn a_color_mask_changes_only_colors_near_the_picked_one() {
    let mask = [100, 100, 100, 20, 0, 100, 0, 0, 0];
    assert!(colored("colorin", [100, 100, 100], mask) > 140);
    assert_eq!(colored("colorout", [100, 200, 100], mask), 100);
    assert_eq!(colored("colorinvin", [100, 100, 100], [100, 100, 100, 20, 1, 100, 0, 0, 0]), 100);
    assert!(colored("colorinvout", [100, 200, 100], [100, 100, 100, 20, 1, 100, 0, 0, 0]) > 140);
    // 38 of 255 is 15%: between half the range and the range, so partly changed.
    let soft = colored("colorsoft", [100, 138, 100], mask);
    assert!(soft > 100 && soft < 200, "{soft}");
}

#[test]
fn a_color_mask_with_a_value_out_of_range_is_refused() {
    let dir = temp("colorbad");
    let mut s = session(&dir);
    doc_on(&mut s, [100, 100, 100, 255]);
    let layer = ids(&mut s)[0].clone();
    for mask in [[256, 0, 0, 20, 0, 100, 0, 0, 0], [0, -1, 0, 20, 0, 100, 0, 0, 0], [0, 0, 0, 0, 0, 100, 0, 0, 0], [0, 0, 0, 101, 0, 100, 0, 0, 0]] {
        err(&mut s, json!({"cmd":"apply_filter","layer":layer,"filter":{"CameraRawColor":mask}}));
    }
}

/// Paints on mid gray (64 by 32). Points and size are percent of the layer.
fn brushed(name: &str, strokes: Value) -> (std::path::PathBuf, Session) {
    let dir = temp(name);
    let mut s = session(&dir);
    doc_on(&mut s, [100, 100, 100, 255]);
    let layer = ids(&mut s)[0].clone();
    let mask = json!({"strokes":strokes,"exposure":100,"contrast":0,"temperature":0,"saturation":0});
    ok(&mut s, json!({"cmd":"brush_adjust","layer":layer,"mask":mask}));
    (dir, s)
}

#[test]
fn a_brush_mask_changes_only_what_was_painted_and_erasing_takes_it_back() {
    let paint = json!({"points":[[25,50],[75,50]],"size":25,"erase":false});
    let (dir, mut s) = brushed("brushon", json!([paint]));
    assert!(pixel(&mut s, &dir, 32, 16)[0] > 140);
    assert_eq!(pixel(&mut s, &dir, 32, 2), [100, 100, 100, 255]);
    let (dir, mut s) = brushed("brusherase", json!([paint, {"points":[[50,50]],"size":25,"erase":true}]));
    assert_eq!(pixel(&mut s, &dir, 32, 16), [100, 100, 100, 255]);
    assert!(pixel(&mut s, &dir, 18, 16)[0] > 140);
    ok(&mut s, json!({"cmd":"undo"}));
    assert_eq!(pixel(&mut s, &dir, 18, 16)[0], 100);
}

#[test]
fn a_brush_mask_with_no_stroke_or_a_value_out_of_range_is_refused() {
    let dir = temp("brushbad");
    let mut s = session(&dir);
    doc_on(&mut s, [100, 100, 100, 255]);
    let layer = ids(&mut s)[0].clone();
    let good = json!({"points":[[50,50]],"size":10,"erase":false});
    for (strokes, exposure) in [(json!([]), 0), (json!([{"points":[],"size":10,"erase":false}]), 0), (json!([{"points":[[50,50]],"size":0,"erase":false}]), 0), (json!([{"points":[[50,101]],"size":10,"erase":false}]), 0), (json!([good]), 501)] {
        err(&mut s, json!({"cmd":"brush_adjust","layer":layer,"mask":{"strokes":strokes,"exposure":exposure,"contrast":0,"temperature":0,"saturation":0}}));
    }
}

fn selected(s: &mut Session) -> Option<[i64; 4]> {
    let state = ok(s, json!({"cmd":"state"}));
    let sel = &state["selection"];
    (!sel.is_null()).then(|| ["x0", "y0", "x1", "y1"].map(|k| sel[k].as_i64().unwrap()))
}

fn select(s: &mut Session, [x0, y0, x1, y1]: [i32; 4]) {
    ok(s, json!({"cmd":"select_rect","x0":x0,"y0":y0,"x1":x1,"y1":y1}));
}

/// Fills exactly x0..x1 by y0..y1 with red.
fn red_area(s: &mut Session, layer: &str, area: [i32; 4]) {
    select(s, area);
    ok(s, json!({"cmd":"fill","layer":layer,"color":[255,0,0]}));
    ok(s, json!({"cmd":"deselect"}));
}

#[test]
fn a_selection_expands_contracts_borders_and_smooths() {
    let dir = temp("modify");
    let mut s = session(&dir);
    new_doc(&mut s);
    let modify = |s: &mut Session, how: &str, by: u32| ok(s, json!({"cmd":"modify_selection","how":how,"by":by}));
    select(&mut s, [10, 10, 20, 20]);
    modify(&mut s, "expand", 2);
    assert_eq!(selected(&mut s), Some([8, 8, 22, 22]));
    select(&mut s, [10, 10, 20, 20]);
    modify(&mut s, "contract", 3);
    assert_eq!(selected(&mut s), Some([13, 13, 17, 17]));
    // A border of 4 reaches 2 px each side of the edge and leaves the middle out.
    select(&mut s, [10, 10, 22, 22]);
    modify(&mut s, "border", 4);
    assert_eq!(selected(&mut s), Some([8, 8, 24, 24]));
    let bg = ids(&mut s)[0].clone();
    ok(&mut s, json!({"cmd":"fill","layer":bg,"color":[0,0,0]}));
    assert_eq!(pixel(&mut s, &dir, 10, 16), [0, 0, 0, 255]);
    assert_eq!(pixel(&mut s, &dir, 16, 16), [255, 255, 255, 255]);
    // Smoothing removes a stray pixel.
    select(&mut s, [30, 10, 31, 11]);
    modify(&mut s, "smooth", 2);
    assert_eq!(selected(&mut s), None);
    assert!(err(&mut s, json!({"cmd":"modify_selection","how":"expand","by":2})).contains("election"));
    select(&mut s, [10, 10, 20, 20]);
    assert!(err(&mut s, json!({"cmd":"modify_selection","how":"expand","by":0})).contains("1 to"));
}

#[test]
fn reselect_grow_and_similar_follow_the_colors() {
    let dir = temp("grow");
    let mut s = session(&dir);
    new_doc(&mut s);
    let bg = ids(&mut s)[0].clone();
    red_area(&mut s, &bg, [4, 4, 20, 20]);
    red_area(&mut s, &bg, [30, 4, 40, 20]);
    select(&mut s, [5, 5, 7, 7]);
    ok(&mut s, json!({"cmd":"deselect"}));
    ok(&mut s, json!({"cmd":"reselect"}));
    assert_eq!(selected(&mut s), Some([5, 5, 7, 7]));
    ok(&mut s, json!({"cmd":"grow_selection"}));
    assert_eq!(selected(&mut s), Some([4, 4, 20, 20]));
    ok(&mut s, json!({"cmd":"grow_selection","similar":true}));
    assert_eq!(selected(&mut s), Some([4, 4, 40, 20]));
}

#[test]
fn crop_to_selection_trim_and_reveal_all_change_the_canvas() {
    let dir = temp("canvasops");
    let mut s = session(&dir);
    new_doc(&mut s);
    let size = |s: &mut Session| {
        let state = ok(s, json!({"cmd":"state"}));
        (state["width"].as_u64().unwrap(), state["height"].as_u64().unwrap())
    };
    let top = add(&mut s);
    red_area(&mut s, &top, [4, 4, 20, 20]);
    select(&mut s, [10, 10, 26, 26]);
    ok(&mut s, json!({"cmd":"crop_to_selection"}));
    assert_eq!(size(&mut s), (16, 16));
    ok(&mut s, json!({"cmd":"reveal_all"}));
    // The layer's red box, 4..20, comes back beside the 10..26 canvas.
    assert_eq!(size(&mut s), (22, 22));
    assert_eq!(pixel(&mut s, &dir, 0, 0), [255, 0, 0, 255]);

    new_doc(&mut s);
    let bg = ids(&mut s)[0].clone();
    red_area(&mut s, &bg, [4, 4, 20, 20]);
    ok(&mut s, json!({"cmd":"trim"}));
    assert_eq!(size(&mut s), (16, 16));
    ok(&mut s, json!({"cmd":"undo"}));
    assert_eq!(size(&mut s), (64, 32));
}

#[test]
fn stroke_paints_the_selection_outline_only() {
    let dir = temp("stroke");
    let mut s = session(&dir);
    new_doc(&mut s);
    select(&mut s, [10, 10, 22, 22]);
    ok(&mut s, json!({"cmd":"stroke_selection","width":2,"color":[0,0,0]}));
    assert_eq!(pixel(&mut s, &dir, 10, 16), [0, 0, 0, 255]);
    assert_eq!(pixel(&mut s, &dir, 16, 16), [255, 255, 255, 255]);
    assert_eq!(pixel(&mut s, &dir, 7, 16), [255, 255, 255, 255]);
    assert_eq!(selected(&mut s), Some([10, 10, 22, 22]));
}

#[test]
fn motion_blur_smears_along_its_angle_and_auto_color_removes_a_cast() {
    let dir = temp("motion");
    let mut s = session(&dir);
    new_doc(&mut s);
    let bg = ids(&mut s)[0].clone();
    red_area(&mut s, &bg, [4, 4, 20, 20]);
    ok(&mut s, json!({"cmd":"apply_filter","layer":bg,"filter":{"MotionBlur":[0,9]}}));
    // Level motion: the left edge softens, the top edge stays sharp.
    let side = pixel(&mut s, &dir, 3, 12);
    assert!(side[1] > 0 && side[1] < 255, "{side:?}");
    assert_eq!(pixel(&mut s, &dir, 12, 3), [255, 255, 255, 255]);

    new_doc(&mut s);
    let bg = ids(&mut s)[0].clone();
    // A blue cast: darks and lights both lean blue.
    ok(&mut s, json!({"cmd":"fill","layer":bg,"color":[50,50,90]}));
    select(&mut s, [0, 0, 32, 32]);
    ok(&mut s, json!({"cmd":"fill","layer":bg,"color":[200,200,240]}));
    ok(&mut s, json!({"cmd":"deselect"}));
    ok(&mut s, json!({"cmd":"apply_filter","layer":bg,"filter":"AutoColor"}));
    for x in [5, 50] {
        let p = pixel(&mut s, &dir, x, 5);
        assert!(p[0].abs_diff(p[2]) <= 2, "{p:?}");
    }
}

#[test]
fn content_aware_fill_rebuilds_a_large_hole_from_the_pattern_around_it() {
    let dir = temp("caf");
    let mut s = session(&dir);
    ok(&mut s, json!({"cmd":"create","name":"c","width":200,"height":160,"background":[40,90,160,255]}));
    let bg = ids(&mut s)[0].clone();
    // Level stripes, 8 px each.
    for top in (0..160).step_by(16) {
        select(&mut s, [0, top, 200, top + 8]);
        ok(&mut s, json!({"cmd":"fill","layer":bg,"color":[220,200,40]}));
    }
    // A red blot wider than the Remove tool reaches.
    red_area(&mut s, &bg, [40, 30, 150, 130]);
    select(&mut s, [40, 30, 150, 130]);
    ok(&mut s, json!({"cmd":"content_aware_fill"}));
    for y in [33, 41, 79, 87, 121] {
        let want = if y % 16 < 8 { [220, 200, 40, 255] } else { [40, 90, 160, 255] };
        assert_eq!(pixel(&mut s, &dir, 95, y), want, "row {y}");
    }
    assert_eq!(selected(&mut s), Some([40, 30, 150, 130]));
    ok(&mut s, json!({"cmd":"undo"}));
    assert_eq!(pixel(&mut s, &dir, 95, 79), [255, 0, 0, 255]);
    ok(&mut s, json!({"cmd":"select_all"}));
    assert!(err(&mut s, json!({"cmd":"content_aware_fill"})).contains("outside"));
}

#[test]
fn last_filter_runs_the_same_filter_again() {
    let dir = temp("lastfilter");
    let mut s = session(&dir);
    new_doc(&mut s);
    let bg = ids(&mut s)[0].clone();
    assert!(err(&mut s, json!({"cmd":"last_filter"})).contains("filter"));
    red_area(&mut s, &bg, [4, 4, 20, 20]);
    ok(&mut s, json!({"cmd":"apply_filter","layer":bg,"filter":{"BoxBlur":2}}));
    // An adjustment in between is not a Filter menu filter.
    ok(&mut s, json!({"cmd":"apply_filter","layer":bg,"filter":"Invert"}));
    ok(&mut s, json!({"cmd":"apply_filter","layer":bg,"filter":"Invert"}));
    let once = pixel(&mut s, &dir, 2, 12);
    ok(&mut s, json!({"cmd":"last_filter"}));
    assert_ne!(pixel(&mut s, &dir, 2, 12), once);
}

#[test]
fn save_a_copy_keeps_the_document_and_revert_returns_to_the_last_save() {
    let dir = temp("revert");
    let mut s = session(&dir);
    new_doc(&mut s);
    let bg = ids(&mut s)[0].clone();
    assert!(err(&mut s, json!({"cmd":"revert"})).contains("no saved version"));
    ok(&mut s, json!({"cmd":"save"}));
    ok(&mut s, json!({"cmd":"fill","layer":bg,"color":[255,0,0]}));
    let copy = dir.join("copy.png");
    ok(&mut s, json!({"cmd":"save_copy","path":copy}));
    assert!(copy.is_file());
    assert_eq!(ok(&mut s, json!({"cmd":"state"}))["name"], "t");
    ok(&mut s, json!({"cmd":"revert"}));
    assert_eq!(pixel(&mut s, &dir, 5, 5), [255, 255, 255, 255]);
    ok(&mut s, json!({"cmd":"undo"}));
    assert_eq!(pixel(&mut s, &dir, 5, 5), [255, 0, 0, 255]);
    // An opened picture goes back to its file.
    ok(&mut s, json!({"cmd":"open","path":copy}));
    let layer = ids(&mut s)[0].clone();
    ok(&mut s, json!({"cmd":"fill","layer":layer,"color":[0,0,255]}));
    ok(&mut s, json!({"cmd":"revert"}));
    assert_eq!(pixel(&mut s, &dir, 5, 5), [255, 0, 0, 255]);
}

#[test]
fn duplicate_document_copies_the_layers_and_toggle_goes_back_and_forth() {
    let dir = temp("duplicate");
    let mut s = session(&dir);
    new_doc(&mut s);
    assert!(err(&mut s, json!({"cmd":"toggle_last_state"})).contains("nothing"));
    let bg = ids(&mut s)[0].clone();
    ok(&mut s, json!({"cmd":"fill","layer":bg,"color":[255,0,0]}));
    ok(&mut s, json!({"cmd":"duplicate_document"}));
    assert_eq!(ok(&mut s, json!({"cmd":"state"}))["name"], "t copy");
    assert_eq!(pixel(&mut s, &dir, 5, 5), [255, 0, 0, 255]);
    ok(&mut s, json!({"cmd":"fill","layer":bg,"color":[0,0,255]}));
    ok(&mut s, json!({"cmd":"toggle_last_state"}));
    assert_eq!(pixel(&mut s, &dir, 5, 5), [255, 0, 0, 255]);
    ok(&mut s, json!({"cmd":"toggle_last_state"}));
    assert_eq!(pixel(&mut s, &dir, 5, 5), [0, 0, 255, 255]);
}

#[test]
fn distort_maps_the_picture_onto_four_corners() {
    let dir = temp("distort");
    let mut s = session(&dir);
    new_doc(&mut s);
    ok(&mut s, json!({"cmd":"add_layer","name":"box"}));
    let layer = ids(&mut s)[1].clone();
    select(&mut s, [10, 10, 30, 30]);
    ok(&mut s, json!({"cmd":"fill","layer":layer,"color":[0,0,0]}));
    ok(&mut s, json!({"cmd":"deselect"}));
    // A trapezoid: the top side narrow, the bottom side wide.
    ok(&mut s, json!({"cmd":"distort","corners":[[20,0],[30,0],[50,30],[0,30]]}));
    assert_eq!(pixel(&mut s, &dir, 25, 2), [0, 0, 0, 255]);
    assert_eq!(pixel(&mut s, &dir, 4, 28), [0, 0, 0, 255]);
    assert_eq!(pixel(&mut s, &dir, 4, 2), [255, 255, 255, 255]);
    ok(&mut s, json!({"cmd":"undo"}));
    assert_eq!(pixel(&mut s, &dir, 25, 2), [255, 255, 255, 255]);
    assert!(err(&mut s, json!({"cmd":"distort","corners":[[0,0],[20,20],[20,0],[0,20]]})).contains("crossing"));
}

#[test]
fn surface_blur_and_dust_and_scratches_smooth_specks_and_keep_edges() {
    let dir = temp("surface");
    let mut s = session(&dir);
    new_doc(&mut s);
    let bg = ids(&mut s)[0].clone();
    // Black left half, white right half, and a faint speck in the white.
    select(&mut s, [0, 0, 32, 32]);
    ok(&mut s, json!({"cmd":"fill","layer":bg,"color":[0,0,0]}));
    select(&mut s, [48, 16, 49, 17]);
    ok(&mut s, json!({"cmd":"fill","layer":bg,"color":[235,235,235]}));
    ok(&mut s, json!({"cmd":"deselect"}));
    for (filter, most) in [(json!({"SurfaceBlur":[3,30]}), 3), (json!({"DustAndScratches":[1,10]}), 0)] {
        ok(&mut s, json!({"cmd":"apply_filter","layer":bg,"filter":filter}));
        assert!(255 - pixel(&mut s, &dir, 48, 16)[0] <= most);
        assert_eq!(pixel(&mut s, &dir, 31, 8), [0, 0, 0, 255]);
        assert_eq!(pixel(&mut s, &dir, 32, 8), [255, 255, 255, 255]);
        ok(&mut s, json!({"cmd":"undo"}));
    }
    // Below the threshold the speck is kept.
    ok(&mut s, json!({"cmd":"apply_filter","layer":bg,"filter":{"DustAndScratches":[1,30]}}));
    assert_eq!(pixel(&mut s, &dir, 48, 16), [235, 235, 235, 255]);
}

#[test]
fn radial_blur_spins_around_or_zooms_from_the_middle() {
    let dir = temp("radial");
    let mut s = session(&dir);
    ok(&mut s, json!({"cmd":"create","name":"r","width":101,"height":101,"background":[255,255,255,255]}));
    let bg = ids(&mut s)[0].clone();
    // A dot straight to the right of the middle.
    select(&mut s, [88, 48, 93, 53]);
    ok(&mut s, json!({"cmd":"fill","layer":bg,"color":[0,0,0]}));
    ok(&mut s, json!({"cmd":"deselect"}));
    for (zoom, smeared, clean) in [(0, [90, 56], [97, 50]), (1, [95, 50], [90, 56])] {
        ok(&mut s, json!({"cmd":"apply_filter","layer":bg,"filter":{"RadialBlur":[30,zoom]}}));
        assert!(pixel(&mut s, &dir, smeared[0], smeared[1])[0] < 250, "zoom {zoom}");
        assert_eq!(pixel(&mut s, &dir, clean[0], clean[1]), [255, 255, 255, 255], "zoom {zoom}");
        assert_eq!(pixel(&mut s, &dir, 50, 50), [255, 255, 255, 255]);
        ok(&mut s, json!({"cmd":"undo"}));
    }
}

#[test]
fn transform_selection_moves_the_selection_and_leaves_the_pixels() {
    let dir = temp("tsel");
    let mut s = session(&dir);
    new_doc(&mut s);
    assert!(err(&mut s, json!({"cmd":"transform_selection","corners":[[0,0],[10,0],[10,10],[0,10]]})).contains("elect"));
    select(&mut s, [5, 5, 15, 15]);
    ok(&mut s, json!({"cmd":"transform_selection","corners":[[20,2],[40,2],[40,22],[20,22]]}));
    assert_eq!(selected(&mut s), Some([20, 2, 40, 22]));
    assert_eq!(pixel(&mut s, &dir, 30, 10), [255, 255, 255, 255]);
}

#[test]
fn smart_sharpen_and_reduce_noise_change_edges_and_noise_as_named() {
    let dir = temp("sharp");
    let mut s = session(&dir);
    new_doc(&mut s);
    let bg = ids(&mut s)[0].clone();
    // Two grays with a faint speck in the right one.
    select(&mut s, [0, 0, 32, 32]);
    ok(&mut s, json!({"cmd":"fill","layer":bg,"color":[80,80,80]}));
    select(&mut s, [32, 0, 64, 32]);
    ok(&mut s, json!({"cmd":"fill","layer":bg,"color":[160,160,160]}));
    select(&mut s, [48, 16, 49, 17]);
    ok(&mut s, json!({"cmd":"fill","layer":bg,"color":[168,168,168]}));
    ok(&mut s, json!({"cmd":"deselect"}));
    ok(&mut s, json!({"cmd":"apply_filter","layer":bg,"filter":{"SmartSharpen":[100,2,100]}}));
    assert!(pixel(&mut s, &dir, 31, 8)[0] < 80);
    assert!(pixel(&mut s, &dir, 32, 8)[0] > 160);
    assert_eq!(pixel(&mut s, &dir, 48, 16)[0], 168);
    ok(&mut s, json!({"cmd":"undo"}));
    ok(&mut s, json!({"cmd":"apply_filter","layer":bg,"filter":{"ReduceNoise":[10,0]}}));
    assert!(pixel(&mut s, &dir, 48, 16)[0] <= 162);
    assert_eq!(pixel(&mut s, &dir, 31, 8)[0], 80);
}

#[test]
fn lens_blur_correction_distort_and_clouds_do_what_their_names_say() {
    let dir = temp("more");
    let mut s = session(&dir);
    ok(&mut s, json!({"cmd":"create","name":"m","width":101,"height":101,"background":[255,255,255,255]}));
    let bg = ids(&mut s)[0].clone();
    let filter = |s: &mut Session, f: Value| ok(s, json!({"cmd":"apply_filter","layer":bg,"filter":f}));
    let block = |s: &mut Session, area: [i32; 4]| {
        select(s, area);
        ok(s, json!({"cmd":"fill","layer":bg,"color":[0,0,0]}));
        ok(s, json!({"cmd":"deselect"}));
    };
    // A disc of radius 3 holds 29 pixels.
    block(&mut s, [50, 50, 51, 51]);
    filter(&mut s, json!({"LensBlur":3}));
    assert_eq!(pixel(&mut s, &dir, 53, 50)[0], 246);
    assert_eq!(pixel(&mut s, &dir, 53, 51)[0], 255);
    filter(&mut s, json!({"LensCorrection":[0,-100]}));
    assert!(pixel(&mut s, &dir, 0, 0)[0] < 128);
    assert!(pixel(&mut s, &dir, 50, 44)[0] > 245);
    ok(&mut s, json!({"cmd":"undo"}));
    ok(&mut s, json!({"cmd":"undo"}));
    ok(&mut s, json!({"cmd":"undo"}));
    // A block 30 to 35 px right of the middle.
    block(&mut s, [80, 45, 86, 56]);
    for (amount, x) in [(100, 70), (-100, 90)] {
        assert_eq!(pixel(&mut s, &dir, x, 50)[0], 255);
        filter(&mut s, json!({"Pinch":amount}));
        assert_eq!(pixel(&mut s, &dir, x, 50)[0], 0, "pinch {amount}");
        ok(&mut s, json!({"cmd":"undo"}));
    }
    ok(&mut s, json!({"cmd":"undo"}));
    // Black left half.
    block(&mut s, [0, 0, 50, 101]);
    filter(&mut s, json!({"Twirl":180}));
    assert_eq!(pixel(&mut s, &dir, 55, 50)[0], 0);
    assert_eq!(pixel(&mut s, &dir, 100, 0)[0], 255);
    ok(&mut s, json!({"cmd":"undo"}));
    filter(&mut s, json!({"Ripple":[8,40]}));
    assert_eq!(pixel(&mut s, &dir, 45, 10)[0], 255);
    assert_eq!(pixel(&mut s, &dir, 55, 30)[0], 0);
    filter(&mut s, json!({"Clouds":[[10,20,30],[200,210,220]]}));
    let first = [pixel(&mut s, &dir, 5, 5), pixel(&mut s, &dir, 90, 70)];
    assert!(first.iter().all(|p| (10..=200).contains(&p[0])));
    assert_ne!(first[0], first[1]);
    filter(&mut s, json!({"Clouds":[[10,20,30],[200,210,220]]}));
    assert_eq!(pixel(&mut s, &dir, 5, 5), first[0]);
}
