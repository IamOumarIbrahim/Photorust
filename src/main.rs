use eframe::egui;
use photorust::gui::PhotoRustApp;
use winit::platform::x11::EventLoopBuilderExtX11;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Photorust")
            .with_app_id("photorust")
            .with_maximized(true)
            .with_min_inner_size([860.0, 560.0]),
        // The window library has no file drag and drop on Wayland, so use X11 (XWayland) when present.
        event_loop_builder: Some(Box::new(|builder| {
            if std::env::var_os("DISPLAY").is_some() {
                builder.with_x11();
            }
        })),
        ..Default::default()
    };

    eframe::run_native(
        "Photorust",
        options,
        Box::new(|cc| Ok(Box::new(PhotoRustApp::new(cc)))),
    )
}
