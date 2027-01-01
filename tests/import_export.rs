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

#[test]
fn test_import_larger_than_canvas_keeps_whole_image() {
    let (root, mut eng) = engine("import");
    // 128x64: left half red, right half blue. Must fit as 64x32, centered.
    let src = RgbaImage::from_fn(128, 64, |x, _| {
        if x < 64 { Rgba([255, 0, 0, 255]) } else { Rgba([0, 0, 255, 255]) }
    });
    let path = root.join("big.png");
    src.save(&path).unwrap();
    let idx = eng.import_image_as_layer(&path).unwrap();
    let layer = &eng.active.as_ref().unwrap().layers[idx];
    assert_eq!(layer.get_pixel(5, 32), [255, 0, 0, 255]);
    assert_eq!(layer.get_pixel(58, 32), [0, 0, 255, 255]);
    assert_eq!(layer.get_pixel(5, 5), [0, 0, 0, 0]);
    std::fs::remove_dir_all(root).unwrap();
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
