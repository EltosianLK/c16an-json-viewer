//! Phần "khung" giao diện: thanh menu, màn hình chào khi chưa mở file, bảng phím tắt.

use eframe::egui::{self, Button, Grid, Key, RichText, Theme, Ui, Window};
use jv_core::format::{Indent, Style};

use crate::app::{JvApp, APP_NAME};
use crate::command::{Command, SHORTCUTS};
use crate::edit::EditKind;

use crate::theme::{load_logo, Palette, ACCENT, NAVY};

/// Kích thước logo trên màn hình chào (px).
const WELCOME_LOGO: f32 = 88.0;

impl JvApp {
    /// Thanh menu Tệp / Sửa / Xem / Trợ giúp. Mục không dùng được bị làm xám.
    pub fn menu_bar(&mut self, ui: &mut Ui) {
        let mut picked = None;
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("Tệp", |ui| {
                self.item(ui, Command::Open, "Mở file…", "Ctrl+O", &mut picked);
                self.item(ui, Command::Save, "Lưu", "Ctrl+S", &mut picked);
                let save_as = Command::SaveAs;
                self.item(ui, save_as, "Lưu thành…", "Ctrl+Shift+S", &mut picked);
                ui.separator();
                self.item(ui, Command::Quit, "Thoát", "Alt+F4", &mut picked);
            });
            ui.menu_button("Sửa", |ui| {
                self.edit_menu(ui, &mut picked);
                ui.separator();
                self.item(ui, Command::Find, "Tìm…", "Ctrl+F", &mut picked);
                self.item(ui, Command::FindNext, "Tìm tiếp", "F3", &mut picked);
                self.item(
                    ui,
                    Command::FindAll,
                    "Tìm tất cả",
                    "Ctrl+Shift+F",
                    &mut picked,
                );
                let case = if self.search.match_case { "✔ " } else { "" };
                let label = format!("{case}Phân biệt hoa thường");
                self.item(ui, Command::ToggleMatchCase, &label, "Alt+C", &mut picked);
                let accents = if self.search.ignore_accents {
                    "✔ "
                } else {
                    ""
                };
                let label = format!("{accents}Bỏ dấu");
                self.item(ui, Command::ToggleAccents, &label, "Alt+D", &mut picked);
                ui.separator();
                self.item(
                    ui,
                    Command::CopyPath,
                    "Copy đường dẫn",
                    "Ctrl+C",
                    &mut picked,
                );
                self.item(ui, Command::CopyValue, "Copy giá trị", "", &mut picked);
            });
            ui.menu_button("Xem", |ui| self.view_menu(ui, &mut picked));
            ui.menu_button("Công cụ", |ui| self.tools_menu(ui, &mut picked));
            ui.menu_button("Trợ giúp", |ui| {
                self.item(ui, Command::ShowShortcuts, "Phím tắt", "", &mut picked);
                ui.separator();
                self.item(
                    ui,
                    Command::Donate,
                    "Mời tác giả ly cafe ☕",
                    "",
                    &mut picked,
                );
            });
        });
        if let Some(cmd) = picked {
            self.run(cmd, &ui.ctx().clone());
        }
    }

    fn edit_menu(&self, ui: &mut Ui, picked: &mut Option<Command>) {
        self.item(ui, Command::Undo, "Hoàn tác", "Ctrl+Z", picked);
        self.item(ui, Command::Redo, "Làm lại", "Ctrl+Y", picked);
        ui.separator();
        for (kind, label, key) in [
            (EditKind::Value, "Sửa giá trị…", "F2"),
            (EditKind::Key, "Đổi tên khoá…", ""),
            (EditKind::InsertAfter, "Thêm phần tử phía sau…", "Insert"),
            (EditKind::Append, "Thêm phần tử vào cuối…", ""),
        ] {
            self.item(ui, Command::Edit(kind), label, key, picked);
        }
        self.item(ui, Command::Delete, "Xoá", "Delete", picked);
    }

    fn view_menu(&self, ui: &mut Ui, picked: &mut Option<Command>) {
        let table = if self.table.is_some() {
            "Về dạng cây"
        } else {
            "Xem dạng bảng"
        };
        self.item(ui, Command::ToggleTable, table, "Ctrl+T", picked);
        self.item(ui, Command::CollapseAll, "Thu gọn tất cả", "", picked);
        ui.separator();
        let theme = ui.ctx().theme();
        for (t, label) in [
            (Theme::Dark, "Giao diện tối"),
            (Theme::Light, "Giao diện sáng"),
        ] {
            if ui.radio(theme == t, label).clicked() {
                *picked = Some(Command::SetTheme(t));
                ui.close();
            }
        }
        ui.separator();
        self.item(ui, Command::ZoomIn, "Phóng to", "Ctrl +", picked);
        self.item(ui, Command::ZoomOut, "Thu nhỏ", "Ctrl −", picked);
        self.item(ui, Command::ZoomReset, "Cỡ mặc định", "Ctrl+0", picked);
    }

    fn tools_menu(&self, ui: &mut Ui, picked: &mut Option<Command>) {
        self.item(ui, Command::Check, "Kiểm tra cấu trúc JSON", "F7", picked);
        ui.separator();
        let compact = Command::Export(Style::Compact);
        self.item(ui, compact, "Xuất bản thu gọn (compact)…", "", picked);
        ui.menu_button("Xuất bản định dạng đẹp (pretty)", |ui| {
            for (indent, label) in [
                (Indent::Spaces(2), "Thụt lề 2 dấu cách…"),
                (Indent::Spaces(4), "Thụt lề 4 dấu cách…"),
                (Indent::Tab, "Thụt lề bằng Tab…"),
            ] {
                self.item(
                    ui,
                    Command::Export(Style::Pretty(indent)),
                    label,
                    "",
                    picked,
                );
            }
        });
        self.item(ui, Command::ExportCsv, "Xuất bảng ra CSV…", "", picked);
        self.item(ui, Command::Stats, "Thống kê trường của mảng", "", picked);
        ui.separator();
        self.item(ui, Command::Zip, "Nén thành file .zip", "", picked);
    }

    /// Một mục menu: ghi lệnh vào `picked` khi được bấm.
    fn item(
        &self,
        ui: &mut Ui,
        cmd: Command,
        label: &str,
        shortcut: &str,
        picked: &mut Option<Command>,
    ) {
        let button = Button::new(label).shortcut_text(shortcut);
        if ui.add_enabled(cmd.enabled(self), button).clicked() {
            *picked = Some(cmd);
        }
    }

    /// Màn hình chào khi chưa mở file: logo, nút mở file, gợi ý kéo-thả và phím tắt.
    pub fn welcome(&mut self, ui: &mut Ui, pal: &Palette) {
        let ctx = ui.ctx().clone();
        if self.logo.is_none() {
            self.logo = load_logo(&ctx);
        }
        let mut picked = None;
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() * 0.22).max(16.0));
            if let Some(logo) = &self.logo {
                let size = egui::vec2(WELCOME_LOGO, WELCOME_LOGO);
                ui.add(egui::Image::from_texture((logo.id(), size)));
            }
            ui.add_space(12.0);
            ui.label(RichText::new(APP_NAME).size(26.0).strong().color(pal.brand));
            ui.label(
                RichText::new("Xem file JSON từ vài KB tới hàng chục GB — mở trong vài giây.")
                    .color(pal.muted),
            );
            ui.add_space(18.0);
            let open = Button::new(RichText::new("Mở file…").size(16.0).strong().color(NAVY))
                .fill(ACCENT)
                .min_size(egui::vec2(180.0, 36.0));
            if ui.add(open).clicked() {
                picked = Some(Command::Open);
            }
            ui.add_space(8.0);
            ui.label(RichText::new("Ctrl+O · hoặc kéo-thả file .json vào cửa sổ").color(pal.muted));
            ui.add_space(4.0);
            if ui.link("Xem phím tắt").clicked() {
                picked = Some(Command::ShowShortcuts);
            }
        });
        if let Some(cmd) = picked {
            self.run(cmd, &ctx);
        }
    }

    /// Bảng phím tắt (đóng bằng nút × hoặc Esc).
    pub fn shortcuts_window(&mut self, ctx: &egui::Context) {
        if !self.show_shortcuts {
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.show_shortcuts = false;
            return;
        }
        Window::new("Phím tắt")
            .open(&mut self.show_shortcuts)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                Grid::new("shortcuts")
                    .striped(true)
                    .spacing([24.0, 6.0])
                    .show(ui, |ui| {
                        for (key, what) in SHORTCUTS {
                            ui.label(RichText::new(*key).monospace().strong());
                            ui.label(*what);
                            ui.end_row();
                        }
                    });
            });
    }
}
