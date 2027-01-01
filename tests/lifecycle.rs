use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use photorust::canvas::{Adjustments, CanvasSpec};
use photorust::config::{ConfigStore, LayoutConfig};
use photorust::engine::{RustEngine, SaveOutcome};
use photorust::error::PhotoRustError;
use photorust::projects::ProjectsStore;

struct TempEnv {
    root: PathBuf,
}

impl TempEnv {
    fn new(name: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("photorust_test_{name}_{nanos}"));
        fs::create_dir_all(&root).unwrap();
        Self { root }
    }

    fn engine(&self) -> RustEngine {
        let projects = ProjectsStore::new(self.root.join("projects"));
        let config = ConfigStore::new(self.root.join("config.toml"));
        RustEngine::new(projects, config)
    }
}

impl Drop for TempEnv {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn full_uml_lifecycle_create_save_update_retire_stop() {
    let env = TempEnv::new("lifecycle");
    let mut eng = env.engine();

    // Launch: readProjectsList() starts empty
    assert!(eng.projects.read_projects_list().unwrap().is_empty());
    assert!(eng.check_project().is_none());

    // Create project -> runProject() reads config
    let spec = CanvasSpec {
        name: "Mountain Sunset".into(),
        width: 128,
        height: 96,
        background: [255, 255, 255, 255],
    };
    let engine_cfg = eng.run_project(spec).unwrap();
    assert!(engine_cfg.max_undo_steps >= 1);
    assert!(eng.check_project().is_some());

    // Read layout config
    let layout = eng.config_store.read_layout_config().unwrap();
    assert!(layout.show_tools_panel);
    assert!(layout.show_layers_panel);

    // First save -> addProject()
    let first = eng.save_project().unwrap();
    assert!(matches!(first, SaveOutcome::Added { .. }));

    // Second save -> updateState()
    let second = eng.save_project().unwrap();
    assert!(matches!(second, SaveOutcome::Updated { .. }));

    // List now contains 1 project
    let list = eng.projects.read_projects_list().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].name, "Mountain Sunset");
    let project_id = list[0].id.clone();

    // Close project with save -> retireProject(true)
    let retired = eng.retire_project(true).unwrap();
    assert!(matches!(retired, Some(SaveOutcome::Updated { .. })));
    assert!(eng.check_project().is_none());

    // Reopen project
    eng.open_project(&project_id).unwrap();
    assert_eq!(eng.check_project().unwrap().id, project_id);

    // Close project without saving -> retireProject(false)
    let no_save = eng.retire_project(false).unwrap();
    assert!(no_save.is_none());
    assert!(eng.check_project().is_none());

    // Stop engine -> stopped
    eng.stop_engine();
    assert!(!eng.running);
    assert!(matches!(
        eng.save_project(),
        Err(PhotoRustError::EngineStopped)
    ));
}

#[test]
fn canvas_editing_layers_undo_redo_and_export() {
    let env = TempEnv::new("editing");
    let mut eng = env.engine();

    eng.run_project(CanvasSpec {
        name: "Sketch".into(),
        width: 64,
        height: 64,
        background: [255, 255, 255, 255],
    })
    .unwrap();

    // Paint and undo/redo
    eng.push_undo_snapshot("Edit");
    eng.active
        .as_mut()
        .unwrap()
        .current_layer_mut()
        .unwrap()
        .stamp_brush(32.0, 32.0, 6.0, [255, 0, 0, 255], 1.0, 1.0, false);
    assert_eq!(
        eng.active
            .as_ref()
            .unwrap()
            .current_layer()
            .unwrap()
            .get_pixel(32, 32),
        [255, 0, 0, 255]
    );

    assert!(eng.undo());
    assert_eq!(
        eng.active
            .as_ref()
            .unwrap()
            .current_layer()
            .unwrap()
            .get_pixel(32, 32),
        [255, 255, 255, 255]
    );
    assert!(eng.redo());
    assert_eq!(
        eng.active
            .as_ref()
            .unwrap()
            .current_layer()
            .unwrap()
            .get_pixel(32, 32),
        [255, 0, 0, 255]
    );

    // Layer management
    eng.add_layer(Some("Overlay".into())).unwrap();
    assert_eq!(eng.active.as_ref().unwrap().layers.len(), 2);
    eng.duplicate_active_layer().unwrap();
    assert_eq!(eng.active.as_ref().unwrap().layers.len(), 3);
    eng.delete_active_layer().unwrap();
    assert_eq!(eng.active.as_ref().unwrap().layers.len(), 2);

    // Adjustments (invert white -> black)
    eng.apply_adjustments(&Adjustments {
        invert: true,
        ..Default::default()
    })
    .unwrap();

    // Export PNG & JPEG
    let png_path = env.root.join("out.png");
    let jpg_path = env.root.join("out.jpg");
    eng.export_flattened(&png_path).unwrap();
    eng.export_flattened(&jpg_path).unwrap();
    assert!(png_path.exists());
    assert!(jpg_path.exists());
}

#[test]
fn layout_config_persistence_and_validation() {
    let env = TempEnv::new("config");
    let cfg = ConfigStore::new(env.root.join("config.toml"));
    let custom_layout = LayoutConfig {
        show_tools_panel: false,
        show_layers_panel: true,
        show_grid: true,
        dark_mode: false,
        ..Default::default()
    };
    cfg.save_layout_config(&custom_layout).unwrap();
    let loaded = cfg.read_layout_config().unwrap();
    assert!(!loaded.show_tools_panel);
    assert!(loaded.show_grid);
    assert!(!loaded.dark_mode);

    let mut eng = env.engine();
    let err = eng
        .run_project(CanvasSpec {
            name: "Bad".into(),
            width: 4,
            height: 4,
            background: [0, 0, 0, 255],
        })
        .unwrap_err();
    assert!(matches!(err, PhotoRustError::InvalidCanvasSize { .. }));
}

#[test]
fn deleted_projects_can_be_restored_or_purged() {
    use photorust::canvas::Layer;
    use photorust::projects::{ProjectMeta, ProjectsStore};

    let root = std::env::temp_dir().join(format!("photorust_trash_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let store = ProjectsStore::new(root.clone());
    let now = chrono::Utc::now();
    let meta = ProjectMeta { id: "a".into(), name: "A".into(), width: 2, height: 2, background: [255; 4], layer_count: 1, created_at: now, updated_at: now, resolution: 72.0 };
    let layer = Layer::new_filled("l".into(), "Background".into(), 2, 2, [255; 4]);
    store.add_project(&meta, &[layer]).unwrap();

    assert!(store.purge_project("a").is_err(), "a live project cannot be purged");
    store.trash_project("a").unwrap();
    assert!(store.read_projects_list().unwrap().is_empty());
    assert_eq!(store.read_deleted_list().unwrap().len(), 1);
    store.restore_project("a").unwrap();
    assert_eq!(store.load_project("a").unwrap().1.len(), 1);
    assert!(store.read_deleted_list().unwrap().is_empty());
    store.trash_project("a").unwrap();
    store.purge_project("a").unwrap();
    assert!(store.read_deleted_list().unwrap().is_empty());
    assert!(!root.join("data").join("a").exists());
    assert!(store.restore_project("a").is_err());
    let _ = std::fs::remove_dir_all(root);
}
