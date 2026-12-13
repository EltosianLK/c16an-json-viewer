//! Phần "khung" giao diện: thanh menu, màn hình chào khi chưa mở file, bảng phím tắt.

use eframe::egui::{self, Button, Grid, Key, RichText, Theme, Ui, Window};
use jv_core::format::{Indent, Style};

use crate::app::{JvApp, APP_NAME};
use crate::command::{Command, SHORTCUTS};
use crate::edit::EditKind;
use crate::help::{guide, HelpPage, LICENSES};

use crate::theme::{load_logo, Palette, ACCENT, NAVY};
use jv_core::i18n::{t, Lang};
#[allow(unused_imports)]
use jv_core::tr;

/// Kích thước logo trên màn hình chào (px).
const WELCOME_LOGO: f32 = 88.0;

impl JvApp {
    /// Thanh menu Tệp / Sửa / Xem / Trợ giúp. Mục không dùng được bị làm xám.
    pub fn menu_bar(&mut self, ui: &mut Ui) {
        let mut picked = None;
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button(t("Tệp"), |ui| {
                self.item(ui, Command::Open, t("Mở file…"), "Ctrl+O", &mut picked);
                self.item(ui, Command::Save, t("Lưu"), "Ctrl+S", &mut picked);
                let save_as = Command::SaveAs;
                self.item(ui, save_as, t("Lưu thành…"), "Ctrl+Shift+S", &mut picked);
                ui.separator();
                self.item(ui, Command::Quit, t("Thoát"), "Alt+F4", &mut picked);
            });
            ui.menu_button(t("Sửa"), |ui| {
                self.edit_menu(ui, &mut picked);
                ui.separator();
                self.item(ui, Command::Find, t("Tìm…"), "Ctrl+F", &mut picked);
                self.item(ui, Command::FindNext, t("Tìm tiếp"), "F3", &mut picked);
                self.item(
                    ui,
                    Command::FindAll,
                    t("Tìm tất cả"),
                    "Ctrl+Shift+F",
                    &mut picked,
                );
                let case = if self.search.match_case { "✔ " } else { "" };
                let label = tr!("{0}Phân biệt hoa thường", case);
                self.item(ui, Command::ToggleMatchCase, &label, "Alt+C", &mut picked);
                let accents = if self.search.ignore_accents {
                    "✔ "
                } else {
                    ""
                };
                let label = tr!("{0}Bỏ dấu", accents);
                self.item(ui, Command::ToggleAccents, &label, "Alt+D", &mut picked);
                ui.separator();
                self.item(
                    ui,
                    Command::CopyPath,
                    t("Copy đường dẫn"),
                    "Ctrl+C",
                    &mut picked,
                );
                self.item(ui, Command::CopyValue, t("Copy giá trị"), "", &mut picked);
            });
            ui.menu_button(t("Xem"), |ui| self.view_menu(ui, &mut picked));
            ui.menu_button(t("Công cụ"), |ui| self.tools_menu(ui, &mut picked));
            ui.menu_button(t("Trợ giúp"), |ui| {
                for page in [HelpPage::Guide, HelpPage::Shortcuts, HelpPage::Licenses] {
                    self.item(
                        ui,
                        Command::ShowHelp(page),
                        page_title(page),
                        "",
                        &mut picked,
                    );
                }
                ui.separator();
                self.item(
                    ui,
                    Command::Donate,
                    t("Mời tác giả ly cafe ☕"),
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
        self.item(ui, Command::Undo, t("Hoàn tác"), "Ctrl+Z", picked);
        self.item(ui, Command::Redo, t("Làm lại"), "Ctrl+Y", picked);
        ui.separator();
        for (kind, label, key) in [
            (EditKind::Value, t("Sửa giá trị…"), "F2"),
            (EditKind::Key, t("Đổi tên khoá…"), ""),
            (EditKind::InsertAfter, t("Thêm phần tử phía sau…"), "Insert"),
            (EditKind::Append, t("Thêm phần tử vào cuối…"), ""),
        ] {
            self.item(ui, Command::Edit(kind), label, key, picked);
        }
        self.item(ui, Command::Delete, t("Xoá"), "Delete", picked);
    }

    fn view_menu(&self, ui: &mut Ui, picked: &mut Option<Command>) {
        let table = if self.table.is_some() {
            t("Về dạng cây")
        } else {
            t("Xem dạng bảng")
        };
        self.item(ui, Command::ToggleTable, table, "Ctrl+T", picked);
        self.item(ui, Command::CollapseAll, t("Thu gọn tất cả"), "", picked);
        ui.separator();
        let theme = ui.ctx().theme();
        for (t, label) in [
            (Theme::Dark, t("Giao diện tối")),
            (Theme::Light, t("Giao diện sáng")),
        ] {
            if ui.radio(theme == t, label).clicked() {
                *picked = Some(Command::SetTheme(t));
                ui.close();
            }
        }
        ui.separator();
        ui.menu_button(language_label(), |ui| self.language_items(ui, picked));
        ui.separator();
        self.item(ui, Command::ZoomIn, t("Phóng to"), "Ctrl +", picked);
        self.item(ui, Command::ZoomOut, t("Thu nhỏ"), "Ctrl −", picked);
        self.item(ui, Command::ZoomReset, t("Cỡ mặc định"), "Ctrl+0", picked);
    }

    fn tools_menu(&self, ui: &mut Ui, picked: &mut Option<Command>) {
        self.item(
            ui,
            Command::Check,
            t("Kiểm tra cấu trúc JSON"),
            "F7",
            picked,
        );
        ui.separator();
        let compact = Command::Export(Style::Compact);
        self.item(ui, compact, t("Xuất bản thu gọn (compact)…"), "", picked);
        ui.menu_button(t("Xuất bản định dạng đẹp (pretty)"), |ui| {
            for (indent, label) in [
                (Indent::Spaces(2), t("Thụt lề 2 dấu cách…")),
                (Indent::Spaces(4), t("Thụt lề 4 dấu cách…")),
                (Indent::Tab, t("Thụt lề bằng Tab…")),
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
        self.item(ui, Command::ExportCsv, t("Xuất bảng ra CSV…"), "", picked);
        self.item(
            ui,
            Command::Stats,
            t("Thống kê trường của mảng"),
            "",
            picked,
        );
        ui.separator();
        self.item(ui, Command::Zip, t("Nén thành file .zip"), "", picked);
    }

    /// Các ngôn ngữ, mỗi mục một nút chọn (tên viết bằng chính ngôn ngữ đó).
    fn language_items(&self, ui: &mut Ui, picked: &mut Option<Command>) {
        for lang in Lang::ALL {
            if ui.radio(self.lang == lang, lang.native_name()).clicked() {
                *picked = Some(Command::SetLang(lang));
                ui.close();
            }
        }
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
                RichText::new(t(
                    "Xem file JSON từ vài KB tới hàng chục GB — mở trong vài giây.",
                ))
                .color(pal.muted),
            );
            ui.add_space(18.0);
            let open = Button::new(RichText::new(t("Mở file…")).size(16.0).strong().color(NAVY))
                .fill(ACCENT)
                .min_size(egui::vec2(180.0, 36.0));
            if ui.add(open).clicked() {
                picked = Some(Command::Open);
            }
            ui.add_space(8.0);
            ui.label(
                RichText::new(t("Ctrl+O · hoặc kéo-thả file .json vào cửa sổ")).color(pal.muted),
            );
            ui.add_space(4.0);
            if ui.link(t("Xem phím tắt")).clicked() {
                picked = Some(Command::ShowHelp(HelpPage::Shortcuts));
            }
            ui.add_space(12.0);
            egui::ComboBox::from_id_salt("welcome-lang")
                .selected_text(self.lang.native_name())
                .show_ui(ui, |ui| self.language_items(ui, &mut picked))
                .response
                .on_hover_text(language_label());
        });
        if let Some(cmd) = picked {
            self.run(cmd, &ctx);
        }
    }

    /// Cửa sổ Trợ giúp: hướng dẫn, phím tắt hoặc giấy phép (đóng bằng nút × hoặc Esc).
    pub fn help_window(&mut self, ctx: &egui::Context) {
        let Some(page) = self.help else {
            return;
        };
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.help = None;
            return;
        }
        let mut open = true;
        let height = ctx.content_rect().height() * 0.7;
        Window::new(page_title(page))
            .id(egui::Id::unique("help-window"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| match page {
                HelpPage::Shortcuts => shortcuts_grid(ui),
                HelpPage::Guide => help_text(ui, guide(self.lang), height),
                HelpPage::Licenses => help_text(ui, LICENSES, height),
            });
        if !open {
            self.help = None;
        }
    }
}

/// Tiêu đề trang trợ giúp (mục menu và tên cửa sổ).
fn page_title(page: HelpPage) -> &'static str {
    match page {
        HelpPage::Guide => t("Hướng dẫn sử dụng"),
        HelpPage::Shortcuts => t("Phím tắt"),
        HelpPage::Licenses => t("Giấy phép"),
    }
}

fn shortcuts_grid(ui: &mut Ui) {
    Grid::new("shortcuts")
        .striped(true)
        .spacing([24.0, 6.0])
        .show(ui, |ui| {
            for (key, what) in SHORTCUTS {
                ui.label(RichText::new(t(key)).monospace().strong());
                ui.label(t(what));
                ui.end_row();
            }
        });
}

/// Văn bản dài (hướng dẫn, giấy phép) trong vùng cuộn, chọn và copy được.
fn help_text(ui: &mut Ui, text: &str, max_height: f32) {
    egui::ScrollArea::vertical()
        .max_height(max_height)
        .show(ui, |ui| {
            ui.set_width(680.0);
            ui.add(egui::Label::new(RichText::new(text).monospace()).selectable(true));
        });
}

/// Nhãn menu ngôn ngữ: luôn kèm chữ "Language" để người không đọc được ngôn ngữ hiện tại vẫn
/// tìm ra.
fn language_label() -> String {
    let local = t("Ngôn ngữ");
    if local == "Language" {
        local.to_string()
    } else {
        format!("{local} / Language")
    }
}
