//! `c16an-json-viewer` — một file chạy cho cả giao diện và dòng lệnh:
//!
//! - `c16an-json-viewer [file.json]` → mở giao diện;
//! - `c16an-json-viewer index|get|gen …` → chế độ dòng lệnh (giống `jv-cli`).
//!
//! Binary là ứng dụng console để CLI in kết quả, chuyển hướng `>` và trả mã thoát đúng.
//! Khi mở giao diện bằng nhấp đúp, Windows tạo console riêng — ứng dụng đóng nó ngay.

mod app;
mod chrome;
mod command;
mod console;
mod document;
mod edit;
mod help;
mod job;
mod results;
mod settings;
mod stats_view;
mod table_view;
mod theme;
mod tools;
#[cfg(test)]
mod ui_tests;
mod view;

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use app::JvApp;
use jv_core::Config;

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().collect();
    if args.get(1).is_some_and(|a| jv_cli::is_cli_invocation(a)) {
        return jv_cli::run(args);
    }
    console::release_own_console();
    match run_gui(args.get(1).map(PathBuf::from)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{}", jv_core::tr!("Lỗi giao diện: {0}", e));
            ExitCode::FAILURE
        }
    }
}

/// Mở cửa sổ giao diện, mở luôn `initial` nếu có.
fn run_gui(initial: Option<PathBuf>) -> eframe::Result {
    let settings = settings::default_path();
    let lang = settings
        .as_deref()
        .and_then(settings::load_lang)
        .unwrap_or_default();
    jv_core::i18n::set_lang(lang);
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
        "c16an-json-viewer",
        options,
        Box::new(move |cc| {
            theme::install(&cc.egui_ctx);
            let mut app = JvApp::new(Config::default());
            app.lang = lang;
            app.settings = settings;
            if let Some(path) = initial {
                let ctx = cc.egui_ctx.clone();
                app.open(path, move || ctx.request_repaint());
            }
            Ok(Box::new(app))
        }),
    )
}
