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
use crate::tools::Task;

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

#[test]
fn quoted_search_matches_whole_value_only() {
    let s = r#"{"a":{"ma":"KH00012"},"b":[{"ma":"KH0001"},{"so_du":3000},{"so_du":300}]}"#;
    let mut h = Harness::with_json(s);
    h.app.search.query = "\"KH0001\"".into();
    h.press(Key::F3, Modifiers::NONE);
    h.run_until(|a| a.search.job.is_none());
    assert_eq!(h.selected_path(), "$.b[0].ma", "bỏ qua KH00012");
    assert!(
        h.app.status.text.contains("khớp chính xác"),
        "{}",
        h.app.status.text
    );
    h.app.search.query = "\"300\"".into();
    h.press(Key::F3, Modifiers::NONE);
    h.run_until(|a| a.search.job.is_none());
    assert_eq!(h.selected_path(), "$.b[2].so_du", "bỏ qua 3000");
    h.app.search.query = "KH0001".into();
    h.press(Key::F3, Modifiers::NONE);
    h.run_until(|a| a.search.job.is_none());
    assert_eq!(
        h.selected_path(),
        "$.a.ma",
        "không ngoặc kép: tìm chuỗi con, quay vòng"
    );
}

#[test]
fn find_all_lists_hits_and_f3_walks_the_list() {
    let s = "{\"a\":{\"ma\":\"KH01\"},\n\"b\":[\"KH01x\",1,\"KH01\"]}";
    let mut h = Harness::with_json(s);
    h.app.search.query = "KH01".into();
    h.press(Key::F, Modifiers::COMMAND | Modifiers::SHIFT);
    h.run_until(|a| a.search.results.as_ref().is_some_and(|r| r.job().is_none()));
    let r = h.app.search.results.as_ref().unwrap();
    let got: Vec<(u64, &str)> = r.hits.iter().map(|x| (x.line, x.path.as_str())).collect();
    assert_eq!(got, [(1, "$.a.ma"), (2, "$.b[0]"), (2, "$.b[2]")]);
    assert_eq!(r.header(), "3 kết quả cho “KH01”");
    assert!(r.to_tsv().contains("2\t"), "{}", r.to_tsv());
    h.press(Key::F3, Modifiers::NONE);
    assert_eq!(h.selected_path(), "$.a.ma");
    h.press(Key::F3, Modifiers::SHIFT);
    assert_eq!(h.selected_path(), "$.b[2]", "Shift+F3 quay vòng về cuối");
    h.app.goto_result(1);
    assert_eq!(h.selected_path(), "$.b[0]");
    assert!(
        h.app.status.text.starts_with("Kết quả 2/3"),
        "{}",
        h.app.status.text
    );
    // Đổi câu tìm: F3 lại là tìm tiếp bình thường, không đi theo bảng cũ.
    h.app.search.query = "\"KH01\"".into();
    assert!(!crate::command::Command::FindPrev.enabled(&h.app));
    h.press(Key::F3, Modifiers::NONE);
    h.run_until(|a| a.search.job.is_none());
    assert_eq!(h.selected_path(), "$.b[2]");
}

#[test]
fn search_ignores_case_until_alt_c() {
    let s = r#"{"a":"HÀ NỘI","b":"hà nội"}"#;
    let mut h = Harness::with_json(s);
    assert!(
        !h.app.search.match_case,
        "mặc định không phân biệt hoa thường"
    );
    h.app.search.query = "hà nội".into();
    h.press(Key::F, Modifiers::COMMAND | Modifiers::SHIFT);
    h.run_until(|a| a.search.results.as_ref().is_some_and(|r| r.job().is_none()));
    let r = h.app.search.results.as_ref().unwrap();
    let got: Vec<&str> = r.hits.iter().map(|x| x.path.as_str()).collect();
    assert_eq!(got, ["$.a", "$.b"]);
    h.press(Key::C, Modifiers::ALT);
    assert!(h.app.search.match_case);
    assert!(
        !crate::command::Command::FindPrev.enabled(&h.app),
        "bảng cũ chạy với tuỳ chọn khác: F3 không đi theo bảng"
    );
    h.press(Key::F, Modifiers::COMMAND | Modifiers::SHIFT);
    h.run_until(|a| a.search.results.as_ref().is_some_and(|r| r.job().is_none()));
    let r = h.app.search.results.as_ref().unwrap();
    assert_eq!(r.hits.len(), 1);
    assert!(
        r.header().contains("phân biệt hoa thường"),
        "{}",
        r.header()
    );
}

#[test]
fn find_all_is_cleared_by_edit() {
    let (mut h, _dir, _path) = open_temp(b"[\"x\",\"x\"]");
    h.app.search.query = "x".into();
    h.command(crate::command::Command::FindAll);
    h.run_until(|a| a.search.results.as_ref().is_some_and(|r| r.job().is_none()));
    assert_eq!(h.app.search.results.as_ref().unwrap().hits.len(), 2);
    h.select("$[0]");
    h.command(crate::command::Command::Delete);
    assert!(
        h.app.search.results.is_none(),
        "offset cũ không còn đúng sau khi sửa"
    );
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
    let report = h.app.report.as_ref().expect("hiện cửa sổ lỗi");
    assert!(
        !report.in_doc,
        "lỗi của file chưa mở được → không có nút nhảy tới"
    );
    assert_eq!(report.diag.location.column, 10);
    h.frame(vec![]); // cửa sổ lỗi vẽ được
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
    h.app.run(
        crate::command::Command::ShowHelp(crate::help::HelpPage::Shortcuts),
        &h.ctx.clone(),
    );
    h.frame(vec![]);
    assert_eq!(h.app.help, Some(crate::help::HelpPage::Shortcuts));
    h.press(Key::Escape, Modifiers::NONE);
    assert!(h.app.help.is_none(), "Esc đóng bảng phím tắt");
}

#[test]
fn help_menu_shows_guide_and_licenses_embedded_in_the_exe() {
    use crate::help::HelpPage;
    let mut h = Harness::empty();
    for page in [HelpPage::Guide, HelpPage::Licenses] {
        h.app
            .run(crate::command::Command::ShowHelp(page), &h.ctx.clone());
        h.frame(vec![]);
        h.frame(vec![]);
        let rect = h
            .ctx
            .memory(|m| m.area_rect(egui::Id::unique("help-window")));
        assert!(
            rect.is_some_and(|r| r.height() > 100.0),
            "{page:?}: {rect:?}"
        );
        h.press(Key::Escape, Modifiers::NONE);
        assert!(h.app.help.is_none());
    }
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

fn run_check(h: &mut Harness) {
    h.app.run(crate::command::Command::Check, &h.ctx.clone());
    assert!(h.app.tool.is_some(), "kiểm tra chạy ở luồng nền");
    h.run_until(|a| a.tool.is_none());
}

#[test]
fn check_valid_document_reports_summary() {
    let mut h = Harness::with_json(r#"{"a":[1,2],"b":{"c":null}}"#);
    run_check(&mut h);
    assert!(!h.app.status.error, "{}", h.app.status.text);
    assert!(
        h.app.status.text.contains("JSON hợp lệ"),
        "{}",
        h.app.status.text
    );
    assert!(
        h.app.status.text.contains("6 giá trị"),
        "{}",
        h.app.status.text
    );
    assert!(h.app.report.is_none());
}

#[test]
fn f7_check_shows_error_window_and_jumps_to_bad_node() {
    // Lập chỉ mục (dễ dãi) mở được, kiểm tra chặt chẽ phát hiện `tru`.
    let mut h = Harness::with_json("{\n  \"a\": [1, 2],\n  \"b\": {\"c\": 01}\n}");
    h.press(Key::F7, Modifiers::NONE);
    assert!(h.app.tool.is_some(), "F7 chạy kiểm tra");
    h.run_until(|a| a.tool.is_none());
    h.frame(vec![]);
    let report = h.app.report.as_ref().expect("có cửa sổ lỗi");
    assert!(report.in_doc);
    assert_eq!(
        (report.diag.location.line, report.diag.location.column),
        (3, 14)
    );
    assert!(report.diag.message.contains("chữ số 0"));
    assert!(h.app.status.error);
    assert_eq!(h.selected_path(), "$.b.c", "cây nhảy tới nút lỗi");
    h.press(Key::Escape, Modifiers::NONE);
    assert!(h.app.report.is_none(), "Esc đóng cửa sổ lỗi");
}

#[test]
fn export_pretty_and_compact_write_files() {
    use jv_core::format::{Indent, Style};
    let mut h = Harness::with_json(r#"{ "a" : [ 1 , "x" ] }"#);
    let dir = tempfile::tempdir().unwrap();
    let pretty = dir.path().join("p.json");
    h.app.start_tool(
        Task::Export(pretty.clone(), Style::Pretty(Indent::Spaces(2))),
        || {},
    );
    h.run_until(|a| a.tool.is_none());
    assert_eq!(
        std::fs::read_to_string(&pretty).unwrap(),
        "{\n  \"a\": [\n    1,\n    \"x\"\n  ]\n}\n"
    );
    assert!(
        h.app.status.text.contains("Đã xuất"),
        "{}",
        h.app.status.text
    );

    let compact = dir.path().join("c.json");
    h.app
        .start_tool(Task::Export(compact.clone(), Style::Compact), || {});
    h.run_until(|a| a.tool.is_none());
    assert_eq!(
        std::fs::read_to_string(&compact).unwrap(),
        r#"{"a":[1,"x"]}"#
    );
}

#[test]
fn export_of_invalid_json_leaves_no_file() {
    use jv_core::format::Style;
    let mut h = Harness::with_json(r#"{"x": [1, 2, ]}"#);
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("c.json");
    h.app
        .start_tool(Task::Export(out.clone(), Style::Compact), || {});
    h.run_until(|a| a.tool.is_none());
    assert!(h.app.report.is_some());
    assert!(!out.exists());
    assert_eq!(
        std::fs::read_dir(dir.path()).unwrap().count(),
        0,
        "không còn file tạm"
    );
}

#[test]
fn opening_file_that_fails_at_first_level_shows_error_window() {
    let mut h = Harness::empty();
    let bad = temp_json(b"[1, 2, ]");
    h.app.open(bad.path().to_path_buf(), || {});
    h.run_until(|a| a.loading.is_none());
    assert!(h.app.doc.is_none());
    let report = h.app.report.as_ref().expect("có cửa sổ lỗi");
    assert_eq!(report.diag.location.column, 8);
    assert!(report.file.ends_with(".json"));
}

#[test]
fn tool_commands_need_an_open_document() {
    let h = Harness::empty();
    assert!(!crate::command::Command::Check.enabled(&h.app));
}

#[test]
fn zip_command_writes_zip_next_to_file_with_original_name() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("báo cáo.json");
    std::fs::write(&input, br#"{"a": [1, 2, 3]}"#).unwrap();
    let mut h = Harness::empty();
    h.app.open(input.clone(), || {});
    h.run_until(|a| a.loading.is_none());
    let ctx = h.ctx.clone();
    h.app.run(crate::command::Command::Zip, &ctx);
    h.run_until(|a| a.tool.is_none());
    let out = dir.path().join("báo cáo.zip");
    let zip = std::fs::read(&out).expect("đã tạo file .zip");
    assert_eq!(&zip[..4], b"PK\x03\x04");
    let name = "báo cáo.json".as_bytes();
    assert_eq!(&zip[30..30 + name.len()], name, "giữ tên file gốc");
    assert!(
        h.app.status.text.contains("Đã nén thành báo cáo.zip"),
        "{}",
        h.app.status.text
    );
}

#[test]
fn zip_works_even_when_json_is_invalid_deep_inside() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("a.json");
    std::fs::write(&input, br#"{"a": {"b": [1,,2]}}"#).unwrap();
    let mut h = Harness::empty();
    h.app.open(input, || {});
    h.run_until(|a| a.loading.is_none());
    let out = dir.path().join("a.zip");
    h.app.start_tool(Task::Zip(out.clone()), || {});
    h.run_until(|a| a.tool.is_none());
    assert!(out.exists());
    assert!(h.app.report.is_none());
}

// ---------------------------------------------------------------- sửa và lưu

/// Mở file tạm có nội dung `content` (thư mục riêng để kiểm tra file sau khi lưu).
fn open_temp(content: &[u8]) -> (Harness, tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("du_lieu.json");
    std::fs::write(&path, content).unwrap();
    let mut h = Harness::empty();
    h.app.open(path.clone(), || {});
    h.run_until(|a| a.loading.is_none());
    assert!(h.app.doc.is_some());
    (h, dir, path)
}

impl Harness {
    fn select(&mut self, path: &str) {
        let doc = self.app.doc.as_mut().unwrap();
        let segs = jv_core::path::parse_path(path).unwrap();
        let entry = jv_core::path::resolve(doc.tree().navigator(), &segs).unwrap();
        doc.reveal(entry.value.start).unwrap();
        assert_eq!(doc.selected_path(), path);
    }

    fn command(&mut self, cmd: crate::command::Command) {
        let ctx = self.ctx.clone();
        self.app.run(cmd, &ctx);
        self.run_until(|a| a.edit_job.is_none() && a.tool.is_none());
    }

    fn edit(&mut self, kind: crate::edit::EditKind, key: &str, value: &str, as_text: bool) {
        self.command(crate::command::Command::Edit(kind));
        let ed = self.app.editor.as_mut().expect("hộp thoại sửa đã mở");
        if !key.is_empty() {
            ed.key = key.to_string();
        }
        ed.value = value.to_string();
        ed.as_text = as_text;
        self.app.apply_editor(|| {});
        assert!(self.app.editor.is_none(), "{}", self.app.status.text);
        self.run_until(|a| a.edit_job.is_none());
    }

    fn selected_raw(&self) -> String {
        let raw = self.app.doc.as_ref().unwrap().selected_raw().unwrap();
        String::from_utf8(raw.to_vec()).unwrap()
    }

    fn save(&mut self) {
        self.command(crate::command::Command::Save);
    }
}

#[test]
fn edit_value_then_save_writes_file_and_clears_dirty() {
    use crate::edit::EditKind;
    let (mut h, _dir, path) = open_temp(b"{\n  \"a\": 1,\n  \"b\": [true]\n}");
    h.select("$.a");
    h.edit(EditKind::Value, "", "42", false);
    assert_eq!(h.selected_raw(), "42", "chọn lại đúng nút vừa sửa");
    assert!(h.app.doc.as_ref().unwrap().is_dirty());
    h.frame(vec![]);
    assert!(h.app.title.starts_with("● "), "{}", h.app.title);
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "{\n  \"a\": 1,\n  \"b\": [true]\n}",
        "chưa lưu thì file gốc nguyên vẹn"
    );
    h.save();
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "{\n  \"a\": 42,\n  \"b\": [true]\n}"
    );
    assert!(!h.app.doc.as_ref().unwrap().is_dirty());
    assert!(
        h.app.status.text.contains("Đã lưu"),
        "{}",
        h.app.status.text
    );
}

#[test]
fn string_value_is_edited_as_plain_text() {
    use crate::edit::EditKind;
    let (mut h, _dir, _) = open_temp(br#"{"ten": "A"}"#);
    h.select("$.ten");
    h.command(crate::command::Command::Edit(EditKind::Value));
    let ed = h.app.editor.as_ref().unwrap();
    assert!(ed.as_text);
    assert_eq!(ed.value, "A", "chuỗi hiện dạng văn bản, không có ngoặc kép");
    h.app.editor = None;
    h.edit(EditKind::Value, "", "Nguyễn \"Văn\" A", true);
    assert_eq!(h.selected_raw(), r#""Nguyễn \"Văn\" A""#);
}

#[test]
fn invalid_value_cannot_be_applied() {
    use crate::edit::EditKind;
    let (mut h, _dir, _) = open_temp(br#"[1]"#);
    h.select("$[0]");
    h.command(crate::command::Command::Edit(EditKind::Value));
    let ed = h.app.editor.as_mut().unwrap();
    ed.value = "[1,,2]".into();
    let err = ed.json_value().unwrap_err();
    assert!(err.contains("dòng 1, cột 4"), "{err}");
    h.app.apply_editor(|| {});
    assert!(h.app.editor.is_some(), "hộp thoại vẫn mở");
    assert!(h.app.edit_job.is_none());
}

#[test]
fn delete_undo_redo_keep_expanded_nodes() {
    use crate::command::Command;
    let (mut h, _dir, path) = open_temp(br#"{"a": [1, 2, 3], "b": {"c": 0}}"#);
    h.select("$.b.c");
    h.select("$.a[1]");
    h.command(Command::Delete);
    let doc = h.app.doc.as_ref().unwrap();
    assert_eq!(
        doc.tree().navigator().bytes(),
        br#"{"a": [1, 3], "b": {"c": 0}}"#
    );
    assert_eq!(h.selected_raw(), "3", "chọn phần tử đứng sau chỗ vừa xoá");
    let rows: Vec<String> = {
        let doc = h.app.doc.as_mut().unwrap();
        let ids = doc.rows().to_vec();
        ids.iter().map(|&id| doc.tree().row(id).label).collect()
    };
    assert!(rows.contains(&"c".to_string()), "b vẫn bung: {rows:?}");
    h.command(Command::Undo);
    assert_eq!(h.selected_raw(), "2");
    assert!(
        !h.app.doc.as_ref().unwrap().is_dirty(),
        "hoàn tác về như lúc mở"
    );
    h.command(Command::Redo);
    h.save();
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        r#"{"a": [1, 3], "b": {"c": 0}}"#
    );
}

#[test]
fn rename_insert_and_append() {
    use crate::edit::EditKind;
    let (mut h, _dir, path) = open_temp(br#"{"a": 1, "list": []}"#);
    h.select("$.a");
    h.edit(EditKind::Key, "ma_kh", "", false);
    h.select("$.ma_kh");
    h.edit(EditKind::InsertAfter, "ten", "Lê B", true);
    assert_eq!(h.app.doc.as_ref().unwrap().selected_path(), "$.ten");
    h.select("$.list");
    h.edit(EditKind::Append, "", "1", false);
    h.select("$.list");
    h.edit(EditKind::Append, "", "{}", false);
    h.save();
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        r#"{"ma_kh": 1, "ten": "Lê B", "list": [1,{}]}"#
    );
}

#[test]
fn edit_commands_depend_on_selection() {
    use crate::command::Command;
    use crate::edit::EditKind;
    let (mut h, _dir, _) = open_temp(br#"[{"k": 1}]"#);
    assert!(!Command::Delete.enabled(&h.app), "không xoá gốc");
    assert!(!Command::Edit(EditKind::InsertAfter).enabled(&h.app));
    assert!(Command::Edit(EditKind::Append).enabled(&h.app));
    assert!(!Command::Save.enabled(&h.app), "chưa sửa thì không cần lưu");
    assert!(!Command::Undo.enabled(&h.app));
    h.select("$[0]");
    assert!(
        !Command::Edit(EditKind::Key).enabled(&h.app),
        "phần tử mảng không có khoá"
    );
    h.select("$[0].k");
    assert!(Command::Edit(EditKind::Key).enabled(&h.app));
    assert!(!Command::Edit(EditKind::Append).enabled(&h.app));
}

#[test]
fn save_keeps_bom_and_keyboard_shortcuts_work() {
    let (mut h, _dir, path) = open_temp(b"\xEF\xBB\xBF[1, 2]");
    h.select("$[0]");
    h.press(Key::Delete, Modifiers::NONE);
    h.run_until(|a| a.edit_job.is_none());
    assert_eq!(
        h.app.doc.as_ref().unwrap().tree().navigator().bytes(),
        b"[2]"
    );
    h.press(Key::S, Modifiers::COMMAND);
    h.run_until(|a| a.tool.is_none());
    assert_eq!(std::fs::read(&path).unwrap(), b"\xEF\xBB\xBF[2]");
}

#[test]
fn alt_d_toggles_accent_insensitive_search() {
    let s = r#"{"a":"Hà Nội","b":"ha noi","c":"Đà Nẵng"}"#;
    let mut h = Harness::with_json(s);
    assert!(!h.app.search.ignore_accents, "mặc định phân biệt dấu");
    h.app.search.query = "ha noi".into();
    let paths = |h: &mut Harness| {
        h.press(Key::F, Modifiers::COMMAND | Modifiers::SHIFT);
        h.run_until(|a| a.search.results.as_ref().is_some_and(|r| r.job().is_none()));
        let r = h.app.search.results.as_ref().unwrap();
        r.hits.iter().map(|x| x.path.clone()).collect::<Vec<_>>()
    };
    assert_eq!(paths(&mut h), ["$.b"]);
    h.press(Key::D, Modifiers::ALT);
    assert!(h.app.search.ignore_accents);
    assert!(
        !crate::command::Command::FindPrev.enabled(&h.app),
        "bảng cũ chạy với tuỳ chọn khác: F3 không đi theo bảng"
    );
    assert_eq!(paths(&mut h), ["$.a", "$.b"]);
    let header = h.app.search.results.as_ref().unwrap().header();
    assert!(header.contains("bỏ dấu"), "{header}");
}

#[test]
fn alt_shortcuts_do_not_type_into_search_box() {
    let mut h = Harness::with_json(r#"{"a":1}"#);
    h.app.search.query = "ha noi".into();
    h.press(Key::F, Modifiers::COMMAND);
    h.frame(vec![]);
    for (key, text) in [(Key::D, "d"), (Key::C, "c")] {
        h.frame(vec![
            Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::ALT,
            },
            Event::Text(text.into()),
        ]);
    }
    assert_eq!(h.app.search.query, "ha noi");
    assert!(h.app.search.ignore_accents && h.app.search.match_case);
}

#[test]
fn ctrl_t_shows_array_as_table_and_exports_csv() {
    let s = r#"[{"id":1,"ten":"Hà Nội","addr":{"city":"HN"}},{"id":2,"ten":"a,b"}]"#;
    let mut h = Harness::with_json(s);
    h.press(Key::T, Modifiers::COMMAND);
    h.run_until(|a| a.table.as_ref().is_some_and(|t| t.table.is_some()));
    let table = h.app.table.as_ref().unwrap().table.clone().unwrap();
    assert_eq!(table.columns(), ["id", "ten", "addr.city"]);
    h.frame(vec![]);
    let nav = h.app.doc.as_ref().unwrap().tree().shared_navigator();
    let rows = table.rows_range(&nav, 1..2, 80).unwrap();
    h.app.pick_row(rows[0].0);
    assert_eq!(h.selected_path(), "$[1]");
    assert!(h.app.status.text.contains("$[1]"), "{}", h.app.status.text);

    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("t.csv");
    h.app.start_tool(Task::Csv(out.clone(), table), || {});
    h.run_until(|a| a.tool.is_none());
    assert_eq!(
        std::fs::read_to_string(&out).unwrap(),
        "\u{FEFF}id,ten,addr.city\r\n1,Hà Nội,HN\r\n2,\"a,b\",\r\n"
    );
    assert!(
        h.app.status.text.contains("2 dòng × 3 cột"),
        "{}",
        h.app.status.text
    );
    h.press(Key::T, Modifiers::COMMAND);
    assert!(h.app.table.is_none(), "Ctrl+T lần nữa: về cây");
}

#[test]
fn table_needs_array_and_closes_when_data_changes() {
    let mut h = Harness::with_json(r#"{"a":[1,2]}"#);
    assert!(!crate::command::Command::ToggleTable.enabled(&h.app));
    let doc = h.app.doc.as_mut().unwrap();
    doc.reveal(5).unwrap();
    assert_eq!(h.selected_path(), "$.a");
    h.press(Key::T, Modifiers::COMMAND);
    h.run_until(|a| a.table.as_ref().is_some_and(|t| t.table.is_some()));
    assert_eq!(h.app.table.as_ref().unwrap().path, "$.a");
    h.frame(vec![]);
    h.app.forget_offsets();
    assert!(h.app.table.is_none());
}

#[test]
fn arrow_keys_move_through_table_rows() {
    let items: Vec<String> = (0..50).map(|i| format!("{{\"n\":{i}}}")).collect();
    let mut h = Harness::with_json(&format!("[{}]", items.join(",")));
    h.press(Key::T, Modifiers::COMMAND);
    h.run_until(|a| a.table.as_ref().is_some_and(|t| t.table.is_some()));
    h.frame(vec![]);
    h.press(Key::End, Modifiers::NONE);
    assert_eq!(h.selected_path(), "$[49]", "End khi chưa chọn dòng nào");
    h.press(Key::Home, Modifiers::NONE);
    h.press(Key::ArrowDown, Modifiers::NONE);
    h.press(Key::ArrowDown, Modifiers::NONE);
    assert_eq!(h.selected_path(), "$[2]");
    h.press(Key::ArrowUp, Modifiers::NONE);
    assert_eq!(h.selected_path(), "$[1]");
    h.press(Key::End, Modifiers::NONE);
    assert_eq!(h.selected_path(), "$[49]");
    assert_eq!(h.app.table.as_ref().unwrap().selected, Some(49));
    h.press(Key::ArrowDown, Modifiers::NONE);
    assert_eq!(h.selected_path(), "$[49]", "dừng ở dòng cuối");
    h.press(Key::Home, Modifiers::NONE);
    assert_eq!(h.selected_path(), "$[0]");
    h.press(Key::PageDown, Modifiers::NONE);
    let after_page = h.app.table.as_ref().unwrap().selected.unwrap();
    assert!(after_page > 1, "PageDown nhảy cả trang: {after_page}");
}

#[test]
fn stats_profile_selected_array_or_open_table() {
    let s = r#"{"x":1,"a":[{"id":1,"t":"p"},{"id":"2"},{"id":null,"t":"p"}]}"#;
    let mut h = Harness::with_json(s);
    assert!(
        !crate::command::Command::Stats.enabled(&h.app),
        "gốc là object"
    );
    h.app.doc.as_mut().unwrap().reveal(10).unwrap();
    assert_eq!(h.selected_path(), "$.a");
    h.app.start_stats(|| {});
    h.run_until(|a| a.stats.as_ref().is_some_and(|s| s.job.is_none()));
    h.frame(vec![]);
    let profile = h.app.stats.as_ref().unwrap().profile().unwrap();
    assert_eq!(profile.rows, 3);
    let id = &profile.fields[0];
    assert_eq!((id.name.as_str(), id.nulls()), ("id", 1));
    assert!(id.mixed_kinds());
    assert_eq!(profile.fields[1].missing(3), 1);
    assert!(
        h.app.status.text.contains("3 phần tử × 2 trường"),
        "{}",
        h.app.status.text
    );

    // Đang xem bảng và đã chọn một dòng: vẫn thống kê cả mảng của bảng.
    h.press(Key::T, Modifiers::COMMAND);
    h.run_until(|a| a.table.as_ref().is_some_and(|t| t.table.is_some()));
    h.press(Key::ArrowDown, Modifiers::NONE);
    assert_eq!(h.selected_path(), "$.a[0]");
    let (_, path) = h.app.stats_target().unwrap();
    assert_eq!(path, "$.a");
    h.app.forget_offsets();
    assert!(h.app.stats.is_none());
}

#[test]
fn language_switch_translates_ui_and_background_jobs_and_is_saved() {
    use jv_core::i18n::Lang;
    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join("cfg").join("settings.txt");
    let mut h = Harness::with_json(r#"[{"a":1},2]"#);
    h.app.settings = Some(settings.clone());
    let ctx = h.ctx.clone();
    h.app.run(crate::command::Command::SetLang(Lang::En), &ctx);
    assert_eq!(crate::settings::load_lang(&settings), Some(Lang::En));
    h.frame(vec![]);
    h.app.copy_path(&ctx);
    assert_eq!(h.app.status.text, "Copied path: $");

    // Bảng dựng ở luồng nền; CSV ghi ở luồng nền: cột "(giá trị)" theo ngôn ngữ giao diện.
    h.press(Key::T, Modifiers::COMMAND);
    h.run_until(|a| a.table.as_ref().is_some_and(|t| t.table.is_some()));
    assert_eq!(h.app.status.text, "Table $ · 2 rows × 2 columns");
    let table = h.app.table.as_ref().unwrap().table.clone().unwrap();
    let out = dir.path().join("t.csv");
    h.app.start_tool(Task::Csv(out.clone(), table), || {});
    h.run_until(|a| a.tool.is_none());
    let csv = std::fs::read_to_string(&out).unwrap();
    assert!(csv.starts_with("\u{FEFF}a,(value)\r\n"), "{csv}");

    h.app.run(crate::command::Command::SetLang(Lang::Ko), &ctx);
    h.frame(vec![]);
    h.app.copy_path(&ctx);
    assert_eq!(h.app.status.text, "경로를 복사했습니다: $");
    assert_eq!(crate::settings::load_lang(&settings), Some(Lang::Ko));
}
