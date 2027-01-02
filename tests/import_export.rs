use image::{Rgba, RgbaImage};
use photorust::canvas::CanvasSpec;
use photorust::config::ConfigStore;
use photorust::engine::RustEngine;
use photorust::projects::ProjectsStore;

fn engine(name: &str) -> (std::path::PathBuf, RustEngine) {
    let root = std::env::temp_dir().join(format!("photorust_io_{name}_{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let mut eng = RustEngine::new(
        ProjectsStore::new(root.join("projects")),
        ConfigStore::new(root.join("config.toml")),
    );
    eng.run_project(CanvasSpec {
        name: "t".into(),
        width: 64,
        height: 64,
        background: [0, 0, 0, 0],
    })
    .unwrap();
    (root, eng)
}

// 128x64 on a 64x64 canvas: left half red, right half blue.
fn import_big(eng: &mut RustEngine, root: &std::path::Path) -> usize {
    let src = RgbaImage::from_fn(128, 64, |x, _| {
        if x < 64 { Rgba([255, 0, 0, 255]) } else { Rgba([0, 0, 255, 255]) }
    });
    let path = root.join("big.png");
    src.save(&path).unwrap();
    eng.import_image_as_layer(&path).unwrap()
}

#[test]
fn test_import_larger_than_canvas_keeps_full_size_through_move_and_save() {
    let (root, mut eng) = engine("import");
    let idx = import_big(&mut eng, &root);
    let layer = &eng.active.as_ref().unwrap().layers[idx];
    assert_eq!((layer.x, layer.y, layer.width, layer.height), (-32, 0, 128, 64));
    let px = |eng: &mut RustEngine, x: usize| {
        let c = eng.active.as_mut().unwrap().composite();
        <[u8; 4]>::try_from(&c[(32 * 64 + x) * 4..][..4]).unwrap()
    };
    assert_eq!((px(&mut eng, 0), px(&mut eng, 63)), ([255, 0, 0, 255], [0, 0, 255, 255]));

    // Drag far right and back: hidden pixels survive.
    let a = eng.active.as_mut().unwrap();
    a.layers[idx].translate(500, 0, 64, 64);
    a.layers[idx].translate(-468, 0, 64, 64);
    a.mark_dirty();
    assert_eq!(px(&mut eng, 0), [255, 0, 0, 255]);
    assert_eq!(px(&mut eng, 63), [255, 0, 0, 255]);

    eng.save_project().unwrap();
    let id = eng.check_project().unwrap().id.clone();
    eng.open_project(&id).unwrap();
    let l = &eng.active.as_ref().unwrap().layers[idx];
    assert_eq!(l.content_bounds(), (0.0, 0.0, 128.0, 64.0));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn test_shrinking_big_layer_shows_whole_image() {
    let (root, mut eng) = engine("shrink");
    let idx = import_big(&mut eng, &root);
    let a = eng.active.as_mut().unwrap();
    let src = a.layers[idx].clone();
    a.layers[idx].transform_from(&src, src.content_bounds(), (0.0, 16.0, 64.0, 48.0), 64, 64);
    a.mark_dirty();
    let c = a.composite();
    assert_eq!(&c[(32 * 64 + 2) * 4..][..4], [255, 0, 0, 255]);
    assert_eq!(&c[(32 * 64 + 61) * 4..][..4], [0, 0, 255, 255]);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn test_fill_keeps_hidden_pixels() {
    let (root, mut eng) = engine("fill");
    let idx = import_big(&mut eng, &root);
    eng.fill_active_layer([0, 255, 0, 255]).unwrap();
    let l = &eng.active.as_ref().unwrap().layers[idx];
    assert_eq!(l.get_pixel(0, 0), [255, 0, 0, 255]);
    assert_eq!(l.get_pixel(64, 0), [0, 255, 0, 255]);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn test_edit_during_preview_keeps_both_and_undoes_in_order() {
    use photorust::canvas::Adjustments;
    let (root, mut eng) = engine("preview");
    eng.fill_active_layer([255, 0, 0, 255]).unwrap();
    eng.update_live_preview(&Adjustments { invert: true, ..Default::default() }, 0);
    eng.add_layer(None).unwrap();
    let px = |e: &RustEngine| e.active.as_ref().unwrap().layers[0].get_pixel(0, 0);
    assert_eq!(px(&eng), [0, 255, 255, 255]);
    assert!(eng.undo());
    assert!(eng.undo());
    assert_eq!(px(&eng), [255, 0, 0, 255]);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn test_blur_does_not_darken_transparent_edges() {
    use photorust::canvas::Layer;
    let mut l = Layer::new_transparent("a".into(), "a".into(), 3, 1);
    l.set_pixel(0, 0, [200, 100, 50, 255]);
    l.box_blur(1);
    assert_eq!(l.get_pixel(1, 0), [200, 100, 50, 85]);
}

#[test]
fn test_export_jpeg_transparent_canvas_is_white() {
    let (root, mut eng) = engine("jpeg");
    let path = root.join("out.jpg");
    eng.export_flattened(&path).unwrap();
    let out = image::open(&path).unwrap().to_rgb8();
    assert!(out.get_pixel(32, 32).0.iter().all(|&c| c >= 250));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn test_adjustments_hue_posterize_threshold_exact_values() {
    use photorust::canvas::{Adjustments, Layer};
    let run = |color, adj: Adjustments| {
        let mut l = Layer::new_filled("a".into(), "a".into(), 1, 1, color);
        l.apply_adjustments(&adj);
        l.get_pixel(0, 0)
    };
    let d = Adjustments::default;
    let red = [255, 0, 0, 255];
    assert_eq!(run(red, Adjustments { hue: 120.0, ..d() }), [0, 255, 0, 255]);
    assert_eq!(run([90, 90, 90, 255], Adjustments { hue: 77.0, ..d() }), [90, 90, 90, 255]);
    let post = |v| run([v, v, v, 255], Adjustments { posterize: 2, ..d() })[0];
    assert_eq!((post(100), post(200)), (0, 255));
    let thr = |v| run([v, v, v, 255], Adjustments { threshold: 128, ..d() })[0];
    assert_eq!((thr(127), thr(128)), (0, 255));
}

#[test]
fn test_paste_makes_a_new_layer_and_undoes() {
    let (root, mut eng) = engine("paste");
    let before = eng.active.as_ref().unwrap().layers[0].pixels.clone();
    let big = [7, 8, 9, 255].repeat(100 * 10);
    eng.paste_as_layer(100, 10, &big).unwrap();
    let a = eng.active.as_ref().unwrap();
    assert_eq!((a.layers.len(), a.active_layer), (2, 1));
    assert_eq!(a.layers[0].pixels, before, "the layer below is untouched");
    assert_eq!(a.layers[1].name, "Layer 1");
    assert_eq!(a.layers[1].content_bounds(), (-18.0, 27.0, 82.0, 37.0));
    assert!(eng.paste_as_layer(2, 2, &[0; 3]).is_err());
    assert!(eng.undo());
    assert_eq!(eng.active.as_ref().unwrap().layers.len(), 1);
    std::fs::remove_dir_all(root).unwrap();
}
