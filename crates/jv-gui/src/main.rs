//! `jv-gui` (c16an JSON Viewer) — xem file JSON rất lớn. Dùng: `jv-gui [file.json]`.
// Bản release trên Windows: không mở cửa sổ console kèm theo GUI.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod chrome;
mod command;
mod document;
mod job;
mod theme;
#[cfg(test)]
mod ui_tests;
mod view;

use app::JvApp;
use jv_core::Config;

fn main() -> eframe::Result {
    let initial = std::env::args_os().nth(1).map(Into::into);
    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title(app::APP_NAME)
        .with_inner_size([1200.0, 760.0])
        .with_drag_and_drop(true);
    // Icon chỉ là trang trí: PNG nhúng sẵn hỏng thì vẫn chạy với icon mặc định.
    if let Ok(icon) = eframe::icon_data::from_png_bytes(theme::LOGO_PNG) {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "jv-gui",
        options,
        Box::new(move |cc| {
            theme::install(&cc.egui_ctx);
            let mut app = JvApp::new(Config::default());
            if let Some(path) = initial {
                let ctx = cc.egui_ctx.clone();
                app.open(path, move || ctx.request_repaint());
            }
            Ok(Box::new(app))
        }),
    )
}
