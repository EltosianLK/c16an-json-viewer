//! Lệnh người dùng — một nơi xử lý chung cho menu, phím tắt và nút bấm.

use eframe::egui::{self, gui_zoom, Theme, ViewportCommand};
use jv_core::format::Style;

use crate::app::{JvApp, DONATE_URL};
use crate::tools::Task;

/// Một lệnh có thể gọi từ menu, phím tắt hoặc nút.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// Hộp thoại mở file.
    Open,
    /// Đưa con trỏ vào ô tìm kiếm.
    Find,
    /// Tìm tiếp chuỗi trong ô tìm kiếm.
    FindNext,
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
    /// Phóng to giao diện.
    ZoomIn,
    /// Thu nhỏ giao diện.
    ZoomOut,
    /// Cỡ giao diện mặc định.
    ZoomReset,
    /// Hiện bảng phím tắt.
    ShowShortcuts,
    /// Mở trang mời tác giả ly cafe (MoMo) trong trình duyệt.
    Donate,
    /// Đóng ứng dụng.
    Quit,
}

impl Command {
    /// Lệnh có dùng được ở trạng thái hiện tại không (menu xám đi khi không).
    pub fn enabled(self, app: &JvApp) -> bool {
        match self {
            Command::FindNext => app.doc.is_some() && !app.search.query.is_empty(),
            Command::Find | Command::CopyPath | Command::CopyValue | Command::CollapseAll => {
                app.doc.is_some()
            }
            Command::Check | Command::Export(_) | Command::Zip => {
                app.doc.is_some() && app.tool.is_none()
            }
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
            Command::Find => self.focus_search = true,
            Command::FindNext => {
                let repaint = ctx.clone();
                self.start_search(move || repaint.request_repaint());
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
            Command::ZoomIn => gui_zoom::zoom_in(ctx),
            Command::ZoomOut => gui_zoom::zoom_out(ctx),
            Command::ZoomReset => ctx.set_zoom_factor(1.0),
            Command::ShowShortcuts => self.show_shortcuts = true,
            Command::Donate => {
                ctx.open_url(egui::OpenUrl::new_tab(DONATE_URL));
                self.set_status(
                    "Đã mở trang mời cafe (MoMo) trong trình duyệt. Cảm ơn bạn!",
                    false,
                );
            }
            Command::Quit => ctx.send_viewport_cmd(ViewportCommand::Close),
        }
    }
}

/// Phím tắt hiển thị trong menu và bảng phím tắt: (phím, mô tả).
pub const SHORTCUTS: &[(&str, &str)] = &[
    ("Ctrl+O", "Mở file"),
    ("Ctrl+F", "Tìm trong file"),
    ("F3", "Tìm tiếp (quay vòng về đầu)"),
    ("Ctrl+C", "Copy đường dẫn JSONPath"),
    ("F7", "Kiểm tra cấu trúc JSON (báo dòng, cột lỗi)"),
    ("↑ / ↓", "Chọn dòng trên / dưới"),
    ("→ / Enter", "Bung nút, bung rồi thì vào con đầu"),
    ("←", "Thu nút, thu rồi thì về cha"),
    ("PageUp / PageDown", "Nhảy 20 dòng"),
    ("Home / End", "Dòng đầu / cuối"),
    ("Ctrl + / Ctrl −", "Phóng to / thu nhỏ giao diện"),
    ("Nhấp đúp", "Bung / thu nút"),
];
