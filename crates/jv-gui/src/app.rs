//! Trạng thái ứng dụng và các hành động (mở file, tìm kiếm, copy, phím tắt).
//! Phần vẽ nằm ở `view.rs`.

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{self, Event, Key, Modifiers};
use jv_core::location::Diagnostic;
use jv_core::preview::{group_digits, human_size};
use jv_core::search::{Query, DEFAULT_CHUNK};
use jv_core::{Config, FileSource, JvError, StructuralIndex};

use crate::command::Command;
use crate::document::Document;
use crate::edit::{EditJob, Editor};
use crate::help::HelpPage;
use crate::job::Job;
use crate::results::Results;
use crate::settings;
use crate::stats_view::StatsView;
use crate::table_view::TableView;
use crate::tools::{ErrorReport, ToolJob};
use jv_core::i18n::{t, Lang};
#[allow(unused_imports)]
use jv_core::tr;

/// Tên ứng dụng (tiêu đề cửa sổ).
pub const APP_NAME: &str = "c16an JSON Viewer";
/// Trang nhận ủng hộ (MoMo) của tác giả — mở bằng trình duyệt, repo không chứa thông tin ngân hàng.
pub const DONATE_URL: &str = "https://me.momo.vn/1WfbFntmimCvCvtR";

/// Giá trị lớn hơn ngưỡng này không được copy vào clipboard.
pub const MAX_COPY_BYTES: usize = 16 << 20;

/// Kết quả job lập chỉ mục.
pub struct Loaded {
    path: PathBuf,
    src: Arc<FileSource>,
    index: StructuralIndex,
}

/// Kết quả job mở file: đã lập chỉ mục, hoặc JSON hỏng đã được định vị lỗi.
pub type Opened = Result<Loaded, Diagnostic>;

/// Dòng trạng thái ở đáy cửa sổ.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Status {
    /// Nội dung.
    pub text: String,
    /// Hiển thị màu lỗi.
    pub error: bool,
}

/// Trạng thái tìm kiếm.
#[derive(Default)]
pub struct Search {
    /// Nội dung ô tìm kiếm.
    pub query: String,
    /// Phân biệt hoa thường (nút `Aa`; mặc định không phân biệt).
    pub match_case: bool,
    /// Bỏ dấu tiếng Việt (nút `Bỏ dấu`; mặc định tắt).
    pub ignore_accents: bool,
    /// (chuỗi, offset) của kết quả gần nhất — F3 tìm tiếp sau offset này.
    last: Option<(String, u64)>,
    /// Job đang chạy kèm chuỗi đang tìm.
    pub job: Option<(Job<Option<u64>>, String)>,
    /// Bảng kết quả "Tìm tất cả" (Ctrl+Shift+F).
    pub results: Option<Results>,
}

impl Search {
    /// Bỏ mọi thứ suy ra từ dữ liệu cũ (offset không còn đúng), giữ câu đang gõ và tuỳ chọn.
    /// Gọi ở mọi chỗ thay tài liệu.
    pub fn invalidate(&mut self) {
        *self = Search {
            query: std::mem::take(&mut self.query),
            match_case: self.match_case,
            ignore_accents: self.ignore_accents,
            ..Search::default()
        };
    }

    /// `text` đã phân tích theo tuỳ chọn hoa thường / dấu hiện tại.
    pub fn parse(&self, text: &str) -> Query {
        Query::parse(text)
            .ignore_case(!self.match_case)
            .ignore_accents(self.ignore_accents)
    }
}

/// Ghi chú chế độ cho dòng trạng thái, ví dụ ` (khớp chính xác, phân biệt hoa thường)`.
pub fn mode_note(query: &Query) -> String {
    let exact = query.exact.then_some(t("khớp chính xác"));
    let case = (!query.ignore_case).then_some(t("phân biệt hoa thường"));
    let accents = query.ignore_accents.then_some(t("bỏ dấu"));
    let notes: Vec<&str> = exact.into_iter().chain(case).chain(accents).collect();
    if notes.is_empty() {
        String::new()
    } else {
        format!(" ({})", notes.join(", "))
    }
}

/// Ứng dụng.
pub struct JvApp {
    pub cfg: Config,
    pub doc: Option<Document>,
    pub loading: Option<Job<Opened>>,
    /// Job kiểm tra / xuất / nén / lưu đang chạy.
    pub tool: Option<ToolJob>,
    /// Hộp thoại sửa đang mở.
    pub editor: Option<Editor>,
    /// Job áp dụng thay đổi đang chạy.
    pub edit_job: Option<EditJob>,
    /// Người dùng đã đồng ý đóng dù còn thay đổi chưa lưu.
    pub allow_close: bool,
    /// Lỗi cấu trúc JSON đang hiển thị trong cửa sổ lỗi.
    pub report: Option<ErrorReport>,
    /// Tên file mở gần nhất (để ghi trên cửa sổ lỗi khi mở thất bại).
    pub last_opened: String,
    pub search: Search,
    /// Bảng đang xem (Ctrl+T) thay cho cây.
    pub table: Option<TableView>,
    /// Kết quả "Thống kê trường" (panel dưới).
    pub stats: Option<StatsView>,
    pub status: Status,
    /// Yêu cầu focus ô tìm kiếm ở frame kế tiếp (Ctrl+F).
    pub focus_search: bool,
    /// (dòng đầu, số dòng) đang thấy ở frame trước — để quyết định có cần cuộn.
    pub viewport_rows: (usize, usize),
    /// Tiêu đề cửa sổ hiện tại.
    pub title: String,
    /// Trang trợ giúp đang mở (hướng dẫn, phím tắt, giấy phép).
    pub help: Option<HelpPage>,
    /// Logo c16an (nạp lần đầu khi cần vẽ).
    pub logo: Option<egui::TextureHandle>,
    /// Ngôn ngữ giao diện (đặt cho luồng UI đầu mỗi frame).
    pub lang: Lang,
    /// File cấu hình để lưu ngôn ngữ đã chọn (`None`: không lưu, như trong test).
    pub settings: Option<PathBuf>,
}

impl JvApp {
    /// Ứng dụng rỗng, chưa mở file.
    pub fn new(cfg: Config) -> Self {
        Self {
            cfg,
            doc: None,
            loading: None,
            tool: None,
            editor: None,
            edit_job: None,
            allow_close: false,
            report: None,
            last_opened: String::new(),
            search: Search::default(),
            table: None,
            stats: None,
            status: Status {
                text: t("Mở file JSON (Ctrl+O) hoặc kéo-thả vào cửa sổ.").into(),
                error: false,
            },
            focus_search: false,
            viewport_rows: (0, 30),
            title: String::new(),
            help: None,
            logo: None,
            lang: Lang::Vi,
            settings: None,
        }
    }

    /// Mở file ở luồng nền. Job cũ (nếu có) bị huỷ khi bị thay thế.
    pub fn open(&mut self, path: PathBuf, notify: impl Fn() + Send + 'static) {
        let total = std::fs::metadata(&path).map_or(0, |m| m.len());
        self.last_opened = file_name(&path);
        let label = tr!("Đang lập chỉ mục {0}", self.last_opened);
        let cfg = self.cfg.clone();
        self.loading = Some(Job::spawn(label, total, notify, move |progress, cancel| {
            let src = Arc::new(FileSource::open(&path)?);
            match StructuralIndex::build_with_config(src.bytes(), &cfg, progress, cancel) {
                Ok(index) => Ok(Ok(Loaded { path, src, index })),
                // JSON hỏng: định vị lỗi ngay ở đây, khi dữ liệu còn trong tay.
                Err(e) => Diagnostic::new(&e, src.bytes()).map(Err).ok_or(e),
            }
        }));
        self.set_status("", false);
    }

    /// Bắt đầu (hoặc tiếp tục, F3) tìm kiếm chuỗi trong ô tìm kiếm.
    pub fn start_search(&mut self, notify: impl Fn() + Send + 'static) {
        let Some(doc) = &self.doc else { return };
        let query = self.search.query.clone();
        if query.is_empty() {
            return;
        }
        let from = match &self.search.last {
            Some((q, offset)) if *q == query => offset + 1,
            _ => doc.selected_offset(),
        };
        let nav = doc.tree().shared_navigator();
        let label = tr!("Đang tìm “{0}”", query);
        let parsed = self.search.parse(&query);
        let job = Job::spawn(label, doc.len(), notify, move |progress, cancel| {
            let hit = parsed.find_wrapping(&nav, from, DEFAULT_CHUNK, progress, cancel)?;
            // Lập checkpoint ở đây để reveal trên luồng UI chỉ còn đọc cache.
            if let Some(offset) = hit {
                nav.warm_path(offset)?;
            }
            Ok(hit)
        });
        self.search.job = Some((job, query));
    }

    /// Nhận kết quả các job nền (gọi mỗi frame).
    pub fn poll_jobs(&mut self) {
        if let Some(result) = self.loading.as_mut().and_then(Job::poll) {
            let secs = self
                .loading
                .take()
                .map_or(0.0, |j| j.elapsed().as_secs_f64());
            self.on_loaded(result, secs);
        }
        if let Some(result) = self.search.job.as_mut().and_then(|(job, _)| job.poll()) {
            // Chỉ lấy job ra khi đã có kết quả: drop job đang chạy = huỷ nó.
            if let Some((_, query)) = self.search.job.take() {
                self.on_search_done(result, query);
            }
        }
        self.poll_find_all();
        self.poll_table();
        self.poll_stats();
        self.poll_edit_job();
        if let Some(result) = self.tool.as_mut().and_then(|t| t.job.poll()) {
            if let Some(t) = self.tool.take() {
                self.on_tool_done(result, t.out, t.job.elapsed().as_secs_f64());
            }
        }
    }

    /// Huỷ mọi job đang chạy.
    pub fn cancel_jobs(&mut self) {
        let loading = self.loading.take().is_some();
        let search = self.search.job.take().is_some();
        let edit = self.edit_job.take().is_some();
        let all = self.search.results.as_mut().is_some_and(Results::stop);
        // Bảng còn đang dựng thì đóng luôn (drop job = huỷ).
        let table = self.table.as_ref().is_some_and(|t| t.job.is_some());
        if table {
            self.table = None;
        }
        let stats = self.stats.as_ref().is_some_and(|s| s.job.is_some());
        if stats {
            self.stats = None;
        }
        if loading | search | edit | all | table | stats | self.tool.take().is_some() {
            self.set_status(t("Đã huỷ."), false);
        }
    }

    fn on_loaded(&mut self, result: Result<Opened, JvError>, secs: f64) {
        let loaded = match result {
            Ok(Ok(loaded)) => loaded,
            Ok(Err(diag)) => return self.show_error(diag, false),
            Err(JvError::Cancelled) => return self.set_status(t("Đã huỷ lập chỉ mục."), false),
            Err(e) => return self.set_status(&tr!("Lỗi: {0}", e), true),
        };
        // Giữ một tham chiếu dữ liệu để định vị lỗi nếu dựng cây thất bại
        // (lập chỉ mục dễ dãi cho qua, lỗi nằm ngay ở cấp đầu như `[1, 2, ]`).
        let src = Arc::clone(&loaded.src);
        let bom = src.raw_bytes().len() != src.bytes().len();
        let bytes: Arc<dyn jv_core::ByteSource> = loaded.src;
        match Document::new(loaded.path, bytes, loaded.index, self.cfg.clone()) {
            Ok(mut doc) => {
                doc.edit_state_mut().bom = bom;
                self.on_opened(doc, secs);
            }
            Err(e) => match Diagnostic::new(&e, src.bytes()) {
                Some(diag) => self.show_error(diag, false),
                None => self.set_status(&tr!("Lỗi: {0}", e), true),
            },
        }
    }

    fn on_opened(&mut self, doc: Document, secs: f64) {
        self.set_status(
            &tr!(
                "Đã mở {0} · {1} · {2} container · mở trong {3} s",
                file_name(doc.path()),
                human_size(doc.len()),
                group_digits(doc.container_count() as u64),
                format!("{secs:.2}")
            ),
            false,
        );
        self.doc = Some(doc);
        // Kết quả công cụ / lỗi của file cũ không còn ý nghĩa.
        self.tool = None;
        self.report = None;
        self.editor = None;
        self.edit_job = None;
        self.forget_offsets();
    }

    /// Đổi ngôn ngữ giao diện và lưu lựa chọn.
    pub fn set_language(&mut self, lang: Lang) {
        self.lang = lang;
        jv_core::i18n::set_lang(lang);
        // Tiêu đề cột thống kê đổi chữ: tính lại độ rộng.
        if let Some(stats) = self.stats.as_mut() {
            stats.reset_widths();
        }
        let saved = self
            .settings
            .as_deref()
            .map(|p| settings::save_lang(p, lang));
        if let Some(Err(e)) = saved {
            self.set_status(&tr!("Không lưu được cấu hình: {0}", e), true);
        }
    }

    /// Bỏ mọi thứ gắn với offset của dữ liệu cũ (kết quả tìm, bảng, thống kê). Gọi ở mọi chỗ thay
    /// tài liệu.
    pub fn forget_offsets(&mut self) {
        self.search.invalidate();
        self.table = None;
        self.stats = None;
    }

    fn on_search_done(&mut self, result: Result<Option<u64>, JvError>, query: String) {
        let Some(doc) = self.doc.as_mut() else { return };
        let mode = mode_note(&self.search.parse(&query));
        match result.and_then(|hit| hit.map(|off| doc.reveal(off).map(|_| off)).transpose()) {
            Ok(Some(offset)) => {
                let msg = tr!(
                    "Tìm thấy “{0}”{1} tại offset {2} · {3}",
                    query,
                    mode,
                    offset,
                    doc.selected_path()
                );
                self.search.last = Some((query, offset));
                self.set_status(&msg, false);
            }
            Ok(None) => self.set_status(&tr!("Không tìm thấy “{0}”{1}.", query, mode), true),
            Err(JvError::Cancelled) => self.set_status(t("Đã huỷ tìm kiếm."), false),
            Err(e) => self.set_status(&tr!("Lỗi: {0}", e), true),
        }
    }

    /// Copy JSONPath của nút đang chọn.
    pub fn copy_path(&mut self, ctx: &egui::Context) {
        if let Some(doc) = &self.doc {
            let path = doc.selected_path();
            ctx.copy_text(path.clone());
            self.set_status(&tr!("Đã copy đường dẫn: {0}", path), false);
        }
    }

    /// Copy giá trị raw của nút đang chọn (tối đa [`MAX_COPY_BYTES`]).
    pub fn copy_value(&mut self, ctx: &egui::Context) {
        let Some(raw) = self.doc.as_ref().and_then(Document::selected_raw) else {
            return;
        };
        if raw.len() > MAX_COPY_BYTES {
            let msg = tr!(
                "Giá trị {0} quá lớn để copy (tối đa {1}).",
                human_size(raw.len() as u64),
                human_size(MAX_COPY_BYTES as u64)
            );
            self.set_status(&msg, true);
            return;
        }
        let text = String::from_utf8_lossy(raw).into_owned();
        let size = human_size(raw.len() as u64);
        ctx.copy_text(text);
        self.set_status(&tr!("Đã copy giá trị ({0}).", size), false);
    }

    /// Hộp thoại mở file (Ctrl+O / nút "Mở file").
    pub fn open_dialog(&mut self, ctx: &egui::Context) {
        if !self.confirm_discard() {
            return;
        }
        let picked = rfd::FileDialog::new()
            .add_filter("JSON", &["json", "geojson", "txt"])
            .add_filter(t("Tất cả"), &["*"])
            .pick_file();
        if let Some(path) = picked {
            let ctx = ctx.clone();
            self.open(path, move || ctx.request_repaint());
        }
    }

    /// Phím tắt toàn cục + kéo-thả file. Phím điều hướng chỉ khi không ô nhập nào có focus.
    pub fn handle_input(&mut self, ctx: &egui::Context) {
        let dropped = ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf()));
        if let Some(path) = dropped.filter(|_| self.confirm_discard()) {
            let repaint = ctx.clone();
            self.open(path, move || repaint.request_repaint());
        }
        let typing = ctx.memory(|m| m.focused().is_some());
        let keys = ctx.input_mut(|i| Keys::read(i, typing));
        let commands = [
            (keys.open, Command::Open),
            (keys.find_all, Command::FindAll),
            (keys.find, Command::Find),
            (keys.find_prev, Command::FindPrev),
            (keys.find_next, Command::FindNext),
            (keys.match_case, Command::ToggleMatchCase),
            (keys.accents, Command::ToggleAccents),
            (keys.table, Command::ToggleTable),
            (keys.copy, Command::CopyPath),
            (keys.check, Command::Check),
            (keys.save, Command::Save),
            (keys.save_as, Command::SaveAs),
            (keys.undo, Command::Undo),
            (keys.redo, Command::Redo),
            (keys.edit, Command::Edit(crate::edit::EditKind::Value)),
            (
                keys.insert,
                Command::Edit(crate::edit::EditKind::InsertAfter),
            ),
            (keys.delete, Command::Delete),
        ];
        for (_, cmd) in commands.into_iter().filter(|(pressed, _)| *pressed) {
            self.run(cmd, ctx);
        }
        if let Err(e) = self.navigate(&keys) {
            self.set_status(&tr!("Lỗi: {0}", e), true);
        }
    }

    fn navigate(&mut self, keys: &Keys) -> jv_core::Result<()> {
        if self.table.is_some() {
            return self.navigate_table(keys);
        }
        let Some(doc) = self.doc.as_mut() else {
            return Ok(());
        };
        if keys.up {
            doc.move_by(-1);
        }
        if keys.down {
            doc.move_by(1);
        }
        if keys.page_up {
            doc.move_by(-PAGE_ROWS);
        }
        if keys.page_down {
            doc.move_by(PAGE_ROWS);
        }
        if keys.home {
            doc.move_by(isize::MIN);
        }
        if keys.end {
            doc.move_by(isize::MAX);
        }
        if keys.left {
            doc.collapse_selected();
        }
        if keys.expand {
            doc.expand_selected()?;
        }
        Ok(())
    }

    /// Phím điều hướng khi đang xem bảng: đi theo dòng của bảng.
    fn navigate_table(&mut self, keys: &Keys) -> jv_core::Result<()> {
        let (Some(view), Some(doc)) = (self.table.as_mut(), self.doc.as_ref()) else {
            return Ok(());
        };
        let page = view.page();
        let delta = [
            (keys.up, -1),
            (keys.down, 1),
            (keys.page_up, -page),
            (keys.page_down, page),
            (keys.home, i64::MIN),
            (keys.end, i64::MAX),
        ]
        .into_iter()
        .filter(|(pressed, _)| *pressed)
        .map(|(_, d)| d)
        .fold(0i64, i64::saturating_add);
        let pressed = keys.up | keys.down | keys.page_up | keys.page_down | keys.home | keys.end;
        let (Some(table), true) = (view.table.clone(), pressed) else {
            return Ok(());
        };
        let Some(row) = view.move_selection(delta) else {
            return Ok(());
        };
        let nav = doc.tree().shared_navigator();
        if let Some((entry, _)) = table.rows_range(&nav, row..row + 1, 1)?.pop() {
            self.pick_row(entry);
        }
        Ok(())
    }

    /// Đặt dòng trạng thái.
    pub fn set_status(&mut self, text: &str, error: bool) {
        self.status = Status {
            text: text.to_string(),
            error,
        };
    }
}

/// Số dòng nhảy khi PageUp/PageDown.
const PAGE_ROWS: isize = 20;

/// Phím tắt đọc trong một frame.
#[derive(Debug, Default)]
struct Keys {
    open: bool,
    find: bool,
    find_all: bool,
    find_next: bool,
    find_prev: bool,
    match_case: bool,
    accents: bool,
    table: bool,
    copy: bool,
    check: bool,
    save: bool,
    save_as: bool,
    undo: bool,
    redo: bool,
    edit: bool,
    insert: bool,
    delete: bool,
    up: bool,
    down: bool,
    page_up: bool,
    page_down: bool,
    home: bool,
    end: bool,
    left: bool,
    expand: bool,
}

impl Keys {
    fn read(i: &mut egui::InputState, typing: bool) -> Self {
        use Modifiers as M;
        let mut k = Keys {
            open: shortcut(i, M::COMMAND, Key::O),
            find: shortcut(i, M::COMMAND, Key::F),
            find_all: shortcut(i, M::COMMAND | M::SHIFT, Key::F),
            find_next: shortcut(i, M::NONE, Key::F3),
            find_prev: shortcut(i, M::SHIFT, Key::F3),
            check: shortcut(i, M::NONE, Key::F7),
            save: shortcut(i, M::COMMAND, Key::S),
            save_as: shortcut(i, M::COMMAND | M::SHIFT, Key::S),
            match_case: shortcut(i, M::ALT, Key::C),
            accents: shortcut(i, M::ALT, Key::D),
            table: shortcut(i, M::COMMAND, Key::T),
            ..Keys::default()
        };
        if typing {
            return k;
        }
        // Ctrl+C đến dưới dạng `Event::Copy` (egui-winit), không phải phím C.
        k.copy = i.events.iter().any(|e| matches!(e, Event::Copy));
        k.redo = shortcut(i, M::COMMAND | M::SHIFT, Key::Z) | shortcut(i, M::COMMAND, Key::Y);
        k.undo = shortcut(i, M::COMMAND, Key::Z);
        k.edit = shortcut(i, M::NONE, Key::F2);
        k.insert = shortcut(i, M::NONE, Key::Insert);
        k.delete = shortcut(i, M::NONE, Key::Delete);
        k.up = i.consume_key(Modifiers::NONE, Key::ArrowUp);
        k.down = i.consume_key(Modifiers::NONE, Key::ArrowDown);
        k.page_up = i.consume_key(Modifiers::NONE, Key::PageUp);
        k.page_down = i.consume_key(Modifiers::NONE, Key::PageDown);
        k.home = i.consume_key(Modifiers::NONE, Key::Home);
        k.end = i.consume_key(Modifiers::NONE, Key::End);
        k.left = i.consume_key(Modifiers::NONE, Key::ArrowLeft);
        k.expand = i.consume_key(Modifiers::NONE, Key::ArrowRight)
            | i.consume_key(Modifiers::NONE, Key::Enter);
        k
    }
}

/// Tiêu thụ phím tắt `mods`+`key` với đúng tổ hợp phím bổ trợ. `consume_key` của egui bỏ qua
/// Shift/Alt thừa (Ctrl+F khớp cả Ctrl+Shift+F), nên thứ tự đọc sẽ quyết định lệnh nào chạy.
fn shortcut(i: &mut egui::InputState, mods: Modifiers, key: Key) -> bool {
    let pressed = i.events.iter().any(|e| {
        matches!(e, Event::Key { key: k, pressed: true, modifiers, .. }
            if *k == key && modifiers.matches_exact(mods))
    });
    let hit = pressed && i.consume_key(mods, key);
    if hit && mods.alt {
        // Alt+chữ còn đến kèm `Event::Text` của chữ đó: bỏ đi để không chèn vào ô đang gõ.
        i.events.retain(|e| !matches!(e, Event::Text(_)));
    }
    hit
}

/// Tên file để hiển thị.
pub fn file_name(path: &std::path::Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}
