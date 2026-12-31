use eframe::egui;
use photorust::gui::PhotoRustApp;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Photorust")
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([860.0, 560.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Photorust",
        options,
        Box::new(|cc| Ok(Box::new(PhotoRustApp::new(cc)))),
    )
}
