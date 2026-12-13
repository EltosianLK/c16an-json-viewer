//! Lệnh người dùng — một nơi xử lý chung cho menu, phím tắt và nút bấm.

use eframe::egui::{self, gui_zoom, Theme, ViewportCommand};
use jv_core::format::Style;

use crate::app::{JvApp, DONATE_URL};
use crate::edit::EditKind;
use crate::help::HelpPage;
use crate::tools::Task;
use jv_core::i18n::{k, t, Lang};
#[allow(unused_imports)]
use jv_core::tr;

/// Một lệnh có thể gọi từ menu, phím tắt hoặc nút.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// Hộp thoại mở file.
    Open,
    /// Lưu đè file đang mở.
    Save,
    /// Lưu dữ liệu đã sửa ra file khác.
    SaveAs,
    /// Hoàn tác thao tác sửa gần nhất.
    Undo,
    /// Làm lại thao tác vừa hoàn tác.
    Redo,
    /// Mở hộp thoại sửa (giá trị, tên khoá, thêm phần tử).
    Edit(EditKind),
    /// Xoá nút đang chọn.
    Delete,
    /// Đưa con trỏ vào ô tìm kiếm.
    Find,
    /// Tìm tiếp chuỗi trong ô tìm kiếm (bảng "Tìm tất cả" đang mở → kết quả kế tiếp).
    FindNext,
    /// Kết quả trước đó trong bảng "Tìm tất cả".
    FindPrev,
    /// Liệt kê mọi kết quả vào bảng dưới cây.
    FindAll,
    /// Bật / tắt phân biệt hoa thường khi tìm.
    ToggleMatchCase,
    /// Bật / tắt bỏ dấu tiếng Việt khi tìm.
    ToggleAccents,
    /// Xem mảng đang chọn dạng bảng / về cây.
    ToggleTable,
    /// Xuất bảng đang xem ra CSV.
    ExportCsv,
    /// Thống kê các trường của mảng (bảng đang xem hoặc nút đang chọn).
    Stats,
    /// Copy JSONPath của nút đang chọn.
    CopyPath,
    /// Copy giá trị raw của nút đang chọn.
    CopyValue,
    /// Kiểm tra cấu trúc JSON chặt chẽ của file đang mở.
    Check,
    /// Xuất file đang mở ở dạng thu gọn / định dạng đẹp.
    Export(Style),
    /// Nén file đang mở thành `.zip` cạnh file gốc.
    Zip,
    /// Thu gọn toàn bộ cây về gốc.
    CollapseAll,
    /// Đổi giao diện sáng / tối.
    SetTheme(Theme),
    /// Đổi ngôn ngữ giao diện (lưu lại cho lần mở sau).
    SetLang(Lang),
    /// Phóng to giao diện.
    ZoomIn,
    /// Thu nhỏ giao diện.
    ZoomOut,
    /// Cỡ giao diện mặc định.
    ZoomReset,
    /// Mở một trang trợ giúp (hướng dẫn, phím tắt, giấy phép).
    ShowHelp(HelpPage),
    /// Mở trang mời tác giả ly cafe (MoMo) trong trình duyệt.
    Donate,
    /// Đóng ứng dụng.
    Quit,
}

impl Command {
    /// Lệnh có dùng được ở trạng thái hiện tại không (menu xám đi khi không).
    pub fn enabled(self, app: &JvApp) -> bool {
        match self {
            Command::FindNext | Command::FindAll => {
                app.doc.is_some() && !app.search.query.is_empty()
            }
            Command::FindPrev => app.results_active(),
            Command::ToggleTable => {
                app.table.is_some()
                    || app
                        .doc
                        .as_ref()
                        .and_then(|d| d.selected_entry())
                        .is_some_and(|e| e.kind == jv_core::ValueKind::Array)
            }
            Command::ExportCsv => {
                app.tool.is_none() && app.table.as_ref().is_some_and(|t| t.table.is_some())
            }
            Command::Stats => app.stats_target().is_some(),
            Command::Find | Command::CopyPath | Command::CopyValue | Command::CollapseAll => {
                app.doc.is_some()
            }
            Command::Check | Command::Export(_) | Command::Zip => {
                app.doc.is_some() && app.tool.is_none() && app.edit_job.is_none()
            }
            Command::Save => app.can_edit() && app.doc.as_ref().is_some_and(|d| d.is_dirty()),
            Command::SaveAs => {
                app.can_edit() && app.doc.as_ref().is_some_and(|d| d.edit_state().in_memory)
            }
            Command::Undo => app.can_edit() && app.history_can(|h| h.can_undo()),
            Command::Redo => app.can_edit() && app.history_can(|h| h.can_redo()),
            Command::Edit(kind) => app.can_open_editor(kind),
            Command::Delete => app.can_delete(),
            _ => true,
        }
    }
}

impl JvApp {
    /// Thực hiện `cmd` (bỏ qua nếu lệnh đang bị vô hiệu).
    pub fn run(&mut self, cmd: Command, ctx: &egui::Context) {
        if !cmd.enabled(self) {
            return;
        }
        match cmd {
            Command::Open => self.open_dialog(ctx),
            Command::Save => self.save(ctx),
            Command::SaveAs => self.save_as(ctx),
            Command::Undo => {
                let repaint = ctx.clone();
                self.undo(move || repaint.request_repaint());
            }
            Command::Redo => {
                let repaint = ctx.clone();
                self.redo(move || repaint.request_repaint());
            }
            Command::Edit(kind) => self.open_editor(kind),
            Command::Delete => {
                let repaint = ctx.clone();
                self.delete_selected(move || repaint.request_repaint());
            }
            Command::Find => self.focus_search = true,
            Command::FindNext if self.results_active() => self.step_result(true),
            Command::FindNext => {
                let repaint = ctx.clone();
                self.start_search(move || repaint.request_repaint());
            }
            Command::FindPrev => self.step_result(false),
            Command::ToggleMatchCase => {
                self.search.match_case ^= true;
                self.toggled(t("Phân biệt hoa thường"), self.search.match_case);
            }
            Command::ToggleAccents => {
                self.search.ignore_accents ^= true;
                self.toggled(t("Bỏ dấu"), self.search.ignore_accents);
            }
            Command::FindAll => {
                let repaint = ctx.clone();
                self.start_find_all(move || repaint.request_repaint());
            }
            Command::ToggleTable => {
                let repaint = ctx.clone();
                self.toggle_table(move || repaint.request_repaint());
            }
            Command::ExportCsv => self.export_csv(ctx),
            Command::Stats => {
                let repaint = ctx.clone();
                self.start_stats(move || repaint.request_repaint());
            }
            Command::CopyPath => self.copy_path(ctx),
            Command::CopyValue => self.copy_value(ctx),
            Command::Check => {
                let repaint = ctx.clone();
                self.start_tool(Task::Check, move || repaint.request_repaint());
            }
            Command::Export(style) => self.export_dialog(style, ctx),
            Command::Zip => self.zip_current(ctx),
            Command::CollapseAll => {
                if let Some(doc) = self.doc.as_mut() {
                    doc.collapse_all();
                }
            }
            Command::SetTheme(theme) => ctx.set_theme(theme),
            Command::SetLang(lang) => self.set_language(lang),
            Command::ZoomIn => gui_zoom::zoom_in(ctx),
            Command::ZoomOut => gui_zoom::zoom_out(ctx),
            Command::ZoomReset => ctx.set_zoom_factor(1.0),
            Command::ShowHelp(page) => self.help = Some(page),
            Command::Donate => {
                ctx.open_url(egui::OpenUrl::new_tab(DONATE_URL));
                self.set_status(
                    t("Đã mở trang mời cafe (MoMo) trong trình duyệt. Cảm ơn bạn!"),
                    false,
                );
            }
            Command::Quit => ctx.send_viewport_cmd(ViewportCommand::Close),
        }
    }
}

/// Phím tắt hiển thị trong menu và bảng phím tắt: (phím, mô tả).
pub const SHORTCUTS: &[(&str, &str)] = &[
    ("Ctrl+O", k("Mở file")),
    ("Ctrl+S / Ctrl+Shift+S", k("Lưu / Lưu thành…")),
    ("F2", k("Sửa giá trị nút đang chọn")),
    ("Insert", k("Thêm phần tử phía sau nút đang chọn")),
    ("Delete", k("Xoá nút đang chọn")),
    ("Ctrl+Z / Ctrl+Y", k("Hoàn tác / làm lại")),
    ("Ctrl+Enter", k("Áp dụng trong hộp thoại sửa")),
    ("Ctrl+F", k("Tìm trong file")),
    ("F3", k("Tìm tiếp (quay vòng về đầu)")),
    ("Ctrl+Shift+F", k("Tìm tất cả — liệt kê mọi kết quả")),
    (
        "F3 / Shift+F3",
        k("Kết quả kế / trước trong bảng Tìm tất cả"),
    ),
    ("Alt+C", k("Bật / tắt phân biệt hoa thường khi tìm")),
    ("Alt+D", k("Bật / tắt bỏ dấu khi tìm (ha noi khớp Hà Nội)")),
    ("Ctrl+T", k("Xem mảng đang chọn dạng bảng / về cây")),
    ("Ctrl+C", k("Copy đường dẫn JSONPath")),
    ("F7", k("Kiểm tra cấu trúc JSON (báo dòng, cột lỗi)")),
    ("↑ / ↓", k("Chọn dòng trên / dưới")),
    ("→ / Enter", k("Bung nút, bung rồi thì vào con đầu")),
    ("←", k("Thu nút, thu rồi thì về cha")),
    ("PageUp / PageDown", k("Nhảy 20 dòng")),
    ("Home / End", k("Dòng đầu / cuối")),
    ("Ctrl + / Ctrl −", k("Phóng to / thu nhỏ giao diện")),
    (k("Nhấp đúp"), k("Bung / thu nút")),
];

impl JvApp {
    /// Báo trạng thái một tuỳ chọn bật / tắt.
    fn toggled(&mut self, name: &str, on: bool) {
        let state = if on { t("bật") } else { t("tắt") };
        self.set_status(&format!("{name}: {state}."), false);
    }
}
