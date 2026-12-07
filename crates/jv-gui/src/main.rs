//! `jv-gui` — xem file JSON rất lớn. Dùng: `jv-gui [file.json]`.

mod app;
mod document;
mod job;
#[cfg(test)]
mod ui_tests;
mod view;

use app::JvApp;
use jv_core::Config;

fn main() -> eframe::Result {
    let initial = std::env::args_os().nth(1).map(Into::into);
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("JSON Viewer")
            .with_inner_size([1200.0, 760.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };
    eframe::run_native(
        "jv-gui",
        options,
        Box::new(move |cc| {
            let mut app = JvApp::new(Config::default());
            if let Some(path) = initial {
                let ctx = cc.egui_ctx.clone();
                app.open(path, move || ctx.request_repaint());
            }
            Ok(Box::new(app))
        }),
    )
}
