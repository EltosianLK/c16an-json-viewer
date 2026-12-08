//! Test giao diện headless: chạy `JvApp::draw` thật trong `egui::Context::run_ui`,
//! đưa sự kiện phím vào và kiểm tra trạng thái / lệnh xuất ra (clipboard…).

use std::io::Write;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Event, Key, Modifiers, OutputCommand, Pos2, RawInput, Rect};
use jv_core::{Config, StructuralIndex};

use crate::app::JvApp;
use crate::document::Document;

struct Harness {
    ctx: egui::Context,
    app: JvApp,
}

impl Harness {
    fn empty() -> Self {
        Self {
            ctx: egui::Context::default(),
            app: JvApp::new(Config::default()),
        }
    }

    fn with_json(s: &str) -> Self {
        let mut h = Self::empty();
        let bytes = s.as_bytes().to_vec();
        let index = StructuralIndex::build(&bytes, &|_| {}, &AtomicBool::new(false)).unwrap();
        let doc = Document::new(
            "test.json".into(),
            Arc::new(bytes),
            index,
            Config::default(),
        );
        h.app.doc = Some(doc.unwrap());
        h.frame(vec![]);
        h
    }

    fn frame(&mut self, events: Vec<Event>) -> egui::FullOutput {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1200.0, 760.0))),
            events,
            ..RawInput::default()
        };
        let app = &mut self.app;
        let mut out = self.ctx.run_ui(input, |ui| app.draw(ui));
        // Không có backend vẽ: bỏ thay đổi texture (egui yêu cầu xử lý trước khi drop).
        out.textures_delta.clear();
        out
    }

    fn press(&mut self, key: Key, modifiers: Modifiers) -> egui::FullOutput {
        self.frame(vec![Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }])
    }

    fn selected_path(&self) -> String {
        self.app.doc.as_ref().unwrap().selected_path()
    }

    /// Chạy frame cho tới khi `done(app)` hoặc hết thời gian.
    fn run_until(&mut self, done: impl Fn(&JvApp) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !done(&self.app) {
            assert!(Instant::now() < deadline, "quá thời gian chờ job nền");
            std::thread::sleep(Duration::from_millis(5));
            self.frame(vec![]);
        }
    }
}

fn copied(out: &egui::FullOutput) -> Option<&str> {
    out.platform_output.commands.iter().find_map(|c| match c {
        OutputCommand::CopyText(t) => Some(t.as_str()),
        _ => None,
    })
}

#[test]
fn arrow_keys_navigate_and_copy_event_copies_path() {
    let mut h = Harness::with_json(r#"{"a":{"b c":[1,2]},"z":0}"#);
    h.press(Key::ArrowDown, Modifiers::NONE);
    assert_eq!(h.selected_path(), "$.a");
    h.press(Key::ArrowRight, Modifiers::NONE); // bung a
    h.press(Key::Enter, Modifiers::NONE); // đã bung → xuống con đầu
    assert_eq!(h.selected_path(), "$.a['b c']");
    h.press(Key::ArrowLeft, Modifiers::NONE); // lá đang thu → về cha
    assert_eq!(h.selected_path(), "$.a");

    h.press(Key::ArrowDown, Modifiers::NONE);
    let out = h.frame(vec![Event::Copy]); // Ctrl+C từ egui-winit
    assert_eq!(copied(&out), Some("$.a['b c']"));
    assert!(h.app.status.text.contains("$.a['b c']"));
}

#[test]
fn ctrl_f_focuses_search_and_arrows_then_type_into_it() {
    let mut h = Harness::with_json(r#"{"a":1,"b":2}"#);
    h.press(Key::F, Modifiers::COMMAND);
    h.frame(vec![]);
    assert!(
        h.ctx.memory(|m| m.focused().is_some()),
        "ô tìm kiếm phải có focus"
    );
    h.press(Key::ArrowDown, Modifiers::NONE);
    assert_eq!(
        h.selected_path(),
        "$",
        "đang gõ thì phím mũi tên không điều hướng cây"
    );
    h.frame(vec![Event::Text("b\"".into())]);
    assert_eq!(h.app.search.query, "b\"");
}

#[test]
fn search_reveals_match_and_f3_finds_next() {
    let s = r#"{"x":[1,{"k":"needle"}],"y":{"z":"needle!"}}"#;
    let mut h = Harness::with_json(s);
    h.app.search.query = "needle".into();
    h.press(Key::F3, Modifiers::NONE);
    h.run_until(|a| a.search.job.is_none());
    assert_eq!(h.selected_path(), "$.x[1].k");
    assert!(
        h.app.status.text.contains("Tìm thấy"),
        "{}",
        h.app.status.text
    );

    h.press(Key::F3, Modifiers::NONE);
    h.run_until(|a| a.search.job.is_none());
    assert_eq!(h.selected_path(), "$.y.z");

    h.press(Key::F3, Modifiers::NONE); // quay vòng về kết quả đầu
    h.run_until(|a| a.search.job.is_none());
    assert_eq!(h.selected_path(), "$.x[1].k");

    h.app.search.query = "không-có".into();
    h.press(Key::F3, Modifiers::NONE);
    h.run_until(|a| a.search.job.is_none());
    assert!(h.app.status.error);
}

fn temp_json(content: &[u8]) -> tempfile::NamedTempFile {
    let mut f = tempfile::Builder::new().suffix(".json").tempfile().unwrap();
    f.write_all(content).unwrap();
    f
}

#[test]
fn open_file_in_background_then_errors_show_offset() {
    let mut h = Harness::empty();
    h.frame(vec![]);
    let good = temp_json(br#"{"a":[1,2,3]}"#);
    h.app.open(good.path().to_path_buf(), || {});
    h.run_until(|a| a.loading.is_none());
    let doc = h.app.doc.as_ref().expect("đã mở");
    assert_eq!(doc.container_count(), 2);
    assert!(h.app.title.contains(".json"), "{}", h.app.title);
    assert!(
        h.app.title.ends_with("— c16an JSON Viewer"),
        "{}",
        h.app.title
    );

    let bad = temp_json(br#"{"a":[1,2}"#);
    h.app.open(bad.path().to_path_buf(), || {});
    h.run_until(|a| a.loading.is_none());
    assert!(h.app.status.error);
    assert!(
        h.app.status.text.contains("offset 9"),
        "{}",
        h.app.status.text
    );
    assert!(
        h.app.doc.is_some(),
        "lỗi file mới không làm mất file đang xem"
    );
}

#[test]
fn opening_new_file_cancels_previous_job() {
    let mut h = Harness::empty();
    let big = temp_json(format!("[{}0]", "0,".repeat(2_000_000)).as_bytes());
    h.app.cfg.progress_interval = 1024; // kiểm tra huỷ thường xuyên
    h.app.open(big.path().to_path_buf(), || {});
    let small = temp_json(b"[true]");
    h.app.open(small.path().to_path_buf(), || {});
    h.run_until(|a| a.loading.is_none());
    assert_eq!(h.app.doc.as_ref().unwrap().len(), 6, "file mới thắng");
}

#[test]
fn million_visible_rows_render_only_viewport() {
    let body: Vec<String> = (0..1_000_000).map(|i| i.to_string()).collect();
    let mut h = Harness::with_json(&format!("[{}]", body.join(",")));
    let doc = h.app.doc.as_mut().unwrap();
    let groups = doc.rows()[1..].to_vec();
    for g in groups {
        doc.toggle(g).unwrap();
    }
    assert_eq!(doc.rows().len(), 1 + 1000 + 1_000_000);
    let started = Instant::now();
    for _ in 0..3 {
        h.press(Key::PageDown, Modifiers::NONE);
    }
    // Dòng 60 = gốc, nhóm [0 … 999], rồi phần tử [0]…[58].
    assert_eq!(h.selected_path(), "$[58]", "PageDown 3 lần × 20 dòng");
    h.press(Key::End, Modifiers::NONE);
    assert_eq!(h.selected_path(), "$[999999]");
    h.press(Key::PageUp, Modifiers::NONE);
    assert_eq!(h.selected_path(), "$[999979]");
    h.press(Key::Home, Modifiers::NONE);
    assert_eq!(h.selected_path(), "$");
    let per_frame = started.elapsed() / 6;
    eprintln!("frame với > 1 triệu dòng: {per_frame:?}");
    assert!(per_frame < Duration::from_millis(500));
}

#[test]
fn deep_nesting_renders_with_depth_marker() {
    const DEPTH: usize = 100_000;
    let s = format!("{}\"đáy\"{}", "[".repeat(DEPTH), "]".repeat(DEPTH));
    let mut h = Harness::with_json(&s);
    h.app
        .doc
        .as_mut()
        .unwrap()
        .reveal(DEPTH as u64 + 1)
        .unwrap();
    h.frame(vec![]);
    h.frame(vec![]);
    assert_eq!(h.app.doc.as_mut().unwrap().rows().len(), DEPTH + 1);
}

#[test]
fn running_search_job_survives_frames_until_done() {
    // Hồi quy: poll_jobs từng `take()` job mỗi frame → job chậm bị huỷ ngầm.
    let s = r#"{"a":[1,2],"b":{"c":"đích"}}"#;
    let offset = s.find("\"đích\"").unwrap() as u64;
    let mut h = Harness::with_json(s);
    let slow = crate::job::Job::spawn(
        "chậm",
        0,
        || {},
        move |_, _| {
            std::thread::sleep(Duration::from_millis(150));
            Ok(Some(offset))
        },
    );
    h.app.search.job = Some((slow, "đích".into()));
    for _ in 0..5 {
        h.frame(vec![]);
    }
    assert!(
        h.app.search.job.is_some(),
        "job đang chạy không được bị drop"
    );
    h.run_until(|a| a.search.job.is_none());
    assert_eq!(h.selected_path(), "$.b.c");
    assert!(
        h.app.status.text.contains("Tìm thấy"),
        "{}",
        h.app.status.text
    );
}

impl Harness {
    /// Nhấp chuột trái tại `pos` (nhấn ở frame này, nhả ở frame sau).
    fn click(&mut self, pos: Pos2) {
        let button = |pressed| Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        self.frame(vec![Event::PointerMoved(pos), button(true)]);
        self.frame(vec![button(false)]);
    }
}

#[test]
fn welcome_screen_offers_open_and_shortcuts() {
    let mut h = Harness::empty();
    h.frame(vec![]);
    assert!(h.app.logo.is_some(), "màn hình chào nạp logo");
    assert!(!crate::command::Command::CopyPath.enabled(&h.app));
    assert!(!crate::command::Command::FindNext.enabled(&h.app));
    h.app
        .run(crate::command::Command::ShowShortcuts, &h.ctx.clone());
    h.frame(vec![]);
    assert!(h.app.show_shortcuts);
    h.press(Key::Escape, Modifiers::NONE);
    assert!(!h.app.show_shortcuts, "Esc đóng bảng phím tắt");
}

#[test]
fn clicking_anywhere_on_a_row_selects_it() {
    let mut h = Harness::with_json(r#"{"a":1,"b":[1,2],"c":"x"}"#);
    h.frame(vec![]);
    // Nhấp xa bên phải phần chữ: cả dòng là vùng bấm.
    let hit = (0..760)
        .step_by(4)
        .map(|y| Pos2::new(600.0, y as f32))
        .find(|&pos| {
            h.click(pos);
            h.selected_path() != "$"
        });
    assert!(hit.is_some(), "không dòng nào nhận click");
    assert_eq!(h.selected_path(), "$.a", "dòng đầu tiên dưới gốc");
}

#[test]
fn collapse_all_returns_to_root() {
    let mut h = Harness::with_json(r#"{"a":{"b":[1,2,3]}}"#);
    for key in [Key::ArrowDown, Key::ArrowRight, Key::ArrowDown] {
        h.press(key, Modifiers::NONE);
    }
    assert_eq!(h.selected_path(), "$.a.b");
    h.app
        .run(crate::command::Command::CollapseAll, &h.ctx.clone());
    h.frame(vec![]);
    assert_eq!(h.selected_path(), "$");
    assert_eq!(h.app.doc.as_mut().unwrap().rows().len(), 1);
}

#[test]
fn theme_command_switches_visuals() {
    let mut h = Harness::with_json("[1]");
    crate::theme::install(&h.ctx);
    h.app.run(
        crate::command::Command::SetTheme(egui::Theme::Light),
        &h.ctx.clone(),
    );
    h.frame(vec![]);
    assert_eq!(h.ctx.theme(), egui::Theme::Light);
    h.app.run(
        crate::command::Command::SetTheme(egui::Theme::Dark),
        &h.ctx.clone(),
    );
    h.frame(vec![]);
    assert_eq!(h.ctx.theme(), egui::Theme::Dark);
}

#[test]
fn donate_command_opens_momo_link_in_browser() {
    let mut h = Harness::empty();
    let input = RawInput::default();
    let app = &mut h.app;
    let mut out = h.ctx.run_ui(input, |ui| {
        app.run(crate::command::Command::Donate, &ui.ctx().clone());
    });
    out.textures_delta.clear();
    let url = out.platform_output.commands.iter().find_map(|c| match c {
        OutputCommand::OpenUrl(u) => Some(u.url.as_str()),
        _ => None,
    });
    assert_eq!(url, Some(crate::app::DONATE_URL));
    assert!(url.unwrap().starts_with("https://me.momo.vn/"));
}
