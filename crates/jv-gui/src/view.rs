//! Phần vẽ giao diện (lớp mỏng): bố cục, thanh công cụ, tiến độ, cây ảo hoá, panel chi tiết,
//! thanh trạng thái. Menu, màn hình chào, lớp phủ kéo-thả nằm ở `chrome.rs`.

use eframe::egui::{
    self, Align, Button, CentralPanel, Color32, Key, Label, Layout, Panel, ProgressBar, Rect,
    RichText, ScrollArea, Sense, Stroke, TextEdit, Ui, UiBuilder, ViewportCommand,
};
use jv_core::preview::{group_digits, human_size};
use jv_core::{NodeId, RowKind, TreeModel, ValueKind};

use crate::app::{file_name, JvApp, APP_NAME};
use crate::command::Command;
use crate::edit::EditKind;
use crate::job::Job;
use crate::results::Results;
use crate::theme::{Palette, ACCENT};
use jv_core::i18n::t;
#[allow(unused_imports)]
use jv_core::tr;

/// Độ thụt mỗi cấp (px).
const INDENT: f32 = 16.0;
/// Bề rộng vùng mũi tên bung/thu ở đầu dòng (px).
const ARROW_WIDTH: f32 = 16.0;
/// Số cấp thụt tối đa; sâu hơn hiển thị `⋯N` để cây lồng 100.000 cấp vẫn đọc được.
const MAX_INDENT_LEVELS: u32 = 48;
/// Số ký tự tối đa hiển thị trong panel chi tiết (layout văn bản lớn rất tốn).
const MAX_DETAIL_CHARS: usize = 256 << 10;

/// Hành động sinh ra khi vẽ một dòng, áp dụng sau khi vẽ xong.
enum RowAction {
    Select(NodeId),
    Toggle(NodeId),
}

impl eframe::App for JvApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.draw(ui);
    }
}

impl JvApp {
    /// Vẽ một frame (không cần `eframe::Frame` → chạy được headless trong test).
    pub fn draw(&mut self, ui: &mut Ui) {
        jv_core::i18n::set_lang(self.lang);
        let ctx = ui.ctx().clone();
        let pal = Palette::of(ctx.theme());
        self.poll_jobs();
        self.guard_close(&ctx);
        self.handle_input(&ctx);
        self.update_title(&ctx);
        Panel::top("menu").show(ui, |ui| self.menu_bar(ui));
        Panel::top("toolbar").show(ui, |ui| self.toolbar(ui, &pal));
        let finding = self
            .search
            .results
            .as_ref()
            .is_some_and(|r| r.job().is_some());
        let stats = self.stats.as_ref().is_some_and(|s| s.job.is_some());
        let busy = self.loading.is_some() || self.search.job.is_some() || self.tool.is_some();
        if busy || finding || stats || self.edit_job.is_some() {
            Panel::top("progress").show(ui, |ui| self.progress(ui));
        }
        Panel::bottom("status").show(ui, |ui| self.status_bar(ui, &pal));
        if self.search.results.is_some() {
            Panel::bottom("results")
                .resizable(true)
                .default_size(220.0)
                .min_size(80.0)
                .show(ui, |ui| self.results_panel(ui, &pal));
        }
        if self.stats.is_some() {
            Panel::bottom("stats")
                .resizable(true)
                .default_size(240.0)
                .min_size(80.0)
                .show(ui, |ui| self.stats_panel(ui, &pal));
        }
        if self.doc.is_some() {
            Panel::right("detail")
                .resizable(true)
                .default_size(420.0)
                .min_size(240.0)
                .show(ui, |ui| self.detail_panel(ui, &pal));
        }
        CentralPanel::default().show(ui, |ui| {
            if self.table.is_some() {
                self.table_panel(ui, &pal);
            } else if self.doc.is_some() {
                self.tree_panel(ui, &pal);
            } else {
                self.welcome(ui, &pal);
            }
        });
        self.help_window(&ctx);
        self.error_window(&ctx, &pal);
        self.editor_window(&ctx, &pal);
        drop_overlay(&ctx);
    }

    fn update_title(&mut self, ctx: &egui::Context) {
        let title = self.doc.as_ref().map_or_else(
            || APP_NAME.to_string(),
            |d| {
                let mark = if d.is_dirty() { "● " } else { "" };
                format!("{mark}{} — {APP_NAME}", file_name(d.path()))
            },
        );
        if title != self.title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }

    fn toolbar(&mut self, ui: &mut Ui, pal: &Palette) {
        ui.horizontal(|ui| {
            brand(ui, pal);
            ui.separator();
            if let Some(doc) = &self.doc {
                let mark = if doc.is_dirty() { "● " } else { "" };
                let info = tr!(
                    "{0}{1} · {2} · {3} container",
                    mark,
                    file_name(doc.path()),
                    human_size(doc.len()),
                    group_digits(doc.container_count() as u64)
                );
                ui.label(RichText::new(info).color(pal.muted));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                self.search_box(ui)
            });
        });
    }

    /// Ô tìm kiếm + nút "Tìm tiếp" (layout phải → trái).
    fn search_box(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let can_search = Command::FindNext.enabled(self);
        let all = ui
            .add_enabled(can_search, Button::new(t("Tìm tất cả")))
            .on_hover_text(t(
                "Ctrl+Shift+F — liệt kê mọi kết quả (đường dẫn, dòng) vào bảng dưới cây",
            ))
            .clicked();
        let next = ui
            .add_enabled(can_search, Button::new(t("Tìm tiếp")))
            .on_hover_text(t("F3 — tìm tiếp, hết file thì quay về đầu.\n\
                 Gõ trong ngoặc kép, ví dụ \"KH00001\", để chỉ tìm khoá hoặc giá trị đúng bằng \
                 KH00001 (không khớp KH000012)."))
            .clicked();
        ui.toggle_value(&mut self.search.match_case, "Aa")
            .on_hover_text(
                t("Phân biệt hoa thường (Alt+C). Mặc định tắt: \"hà nội\" khớp cả \"HÀ NỘI\", \"Hà Nội\"."),
            );
        ui.toggle_value(&mut self.search.ignore_accents, t("Bỏ dấu"))
            .on_hover_text(
                t("Không phân biệt dấu tiếng Việt (Alt+D): \"ha noi\" khớp \"Hà Nội\", \"d\" khớp \"đ\"; \
                 đúng cả chữ dựng sẵn lẫn tổ hợp (NFC/NFD)."),
            );
        let edit = ui.add_enabled(
            self.doc.is_some(),
            TextEdit::singleline(&mut self.search.query)
                .hint_text(t("Tìm trong file… (Ctrl+F) — \"…\" khớp chính xác"))
                .desired_width(320.0),
        );
        if std::mem::take(&mut self.focus_search) {
            edit.request_focus();
        }
        let entered = edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if next || entered {
            self.run(Command::FindNext, &ctx);
        }
        if all {
            self.run(Command::FindAll, &ctx);
        }
    }

    fn progress(&mut self, ui: &mut Ui) {
        let mut cancel = false;
        if let Some(job) = &self.loading {
            cancel |= progress_row(ui, job);
        }
        if let Some((job, _)) = &self.search.job {
            cancel |= progress_row(ui, job);
        }
        if let Some(job) = self.search.results.as_ref().and_then(Results::job) {
            cancel |= progress_row(ui, job);
        }
        if let Some(tool) = &self.tool {
            cancel |= progress_row(ui, &tool.job);
        }
        if let Some(edit) = &self.edit_job {
            cancel |= progress_row(ui, &edit.job);
        }
        if let Some(job) = self.stats.as_ref().and_then(|s| s.job.as_ref()) {
            cancel |= progress_row(ui, job);
        }
        if cancel {
            self.cancel_jobs();
        }
    }

    fn status_bar(&mut self, ui: &mut Ui, pal: &Palette) {
        ui.horizontal(|ui| {
            let rows = self.doc.as_mut().map(|d| d.rows().len());
            let right = rows.map(|n| tr!("{0} dòng", group_digits(n as u64)));
            let reserve = if right.is_some() { 120.0 } else { 0.0 };
            let width = (ui.available_width() - reserve).max(0.0);
            let mut text = RichText::new(&self.status.text);
            if self.status.error {
                text = text.color(pal.error);
            }
            let size = egui::vec2(width, ui.available_height());
            ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
                ui.add(Label::new(text).truncate());
            });
            if let Some(right) = right {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new(right).color(pal.muted));
                });
            }
        });
    }

    fn tree_panel(&mut self, ui: &mut Ui, pal: &Palette) {
        let Some(doc) = self.doc.as_mut() else { return };
        // Dòng sát nhau để nền chọn/rê liền mạch; chiều cao dòng = chiều cao widget chuẩn.
        ui.spacing_mut().item_spacing.y = 0.0;
        let row_height = ui.spacing().interact_size.y + 2.0;
        let total = doc.rows().len();
        let mut area = ScrollArea::both().auto_shrink(false);
        if let Some(target) = doc.take_scroll_target() {
            let (first, count) = self.viewport_rows;
            if target < first || target + 1 >= first + count {
                let top = target.saturating_sub(count / 2);
                area = area.vertical_scroll_offset(top as f32 * row_height);
            }
        }
        let mut actions = Vec::new();
        let output = area.show_rows(ui, row_height, total, |ui, range| {
            let ids = doc.rows()[range.clone()].to_vec();
            let selected = doc.selected();
            for id in ids {
                let row = RowCtx {
                    tree: doc.tree(),
                    id,
                    selected: id == selected,
                    height: row_height,
                    pal,
                };
                row.draw(ui, &mut actions);
            }
            range
        });
        self.viewport_rows = (output.inner.start, output.inner.len());
        let mut error = None;
        for action in actions {
            let id = match action {
                RowAction::Select(id) | RowAction::Toggle(id) => id,
            };
            doc.select(id);
            if matches!(action, RowAction::Toggle(_)) {
                error = doc.toggle(id).err().or(error);
            }
        }
        if let Some(e) = error {
            self.set_status(&tr!("Lỗi: {0}", e), true);
        }
    }

    fn detail_panel(&mut self, ui: &mut Ui, pal: &Palette) {
        let Some(doc) = self.doc.as_mut() else { return };
        let length = doc.detail().and_then(|d| d.length);
        let row = doc.tree().row(doc.selected());
        let has_value = doc.selected_raw().is_some();
        let info = match (doc.selected_raw(), row.kind) {
            (Some(raw), RowKind::Value(kind)) => {
                format!("{} · {}", kind_name(kind), human_size(raw.len() as u64))
            }
            _ => tr!("Nhóm dải {0}", row.label),
        };
        ui.add_space(4.0);
        section(ui, pal, t("ĐƯỜNG DẪN"));
        ui.add(Label::new(RichText::new(doc.selected_path()).monospace()).wrap());
        ui.label(RichText::new(info).color(pal.muted));
        if let Some(len) = length {
            // Như LENGTH / LENGTHB: số ký tự và số byte UTF-8 của chuỗi đã giải mã.
            let text = tr!(
                "Độ dài: {0} ký tự · {1} byte (UTF-8)",
                group_digits(len.chars),
                group_digits(len.bytes)
            );
            ui.label(RichText::new(text).color(pal.muted));
        }
        ui.add_space(4.0);
        let is_array = matches!(row.kind, RowKind::Value(ValueKind::Array));
        let (copy_path, copy_value, table, stats) = ui
            .horizontal(|ui| {
                let path = ui
                    .button(t("Copy đường dẫn"))
                    .on_hover_text("Ctrl+C")
                    .clicked();
                let value = ui
                    .add_enabled(has_value, Button::new(t("Copy giá trị")))
                    .clicked();
                let table = is_array
                    && self.table.is_none()
                    && ui
                        .button(t("Xem dạng bảng"))
                        .on_hover_text(t("Ctrl+T — mỗi phần tử một dòng, xuất được CSV"))
                        .clicked();
                let stats = is_array
                    && ui
                        .button(t("Thống kê"))
                        .on_hover_text(t(
                            "Đếm có / thiếu / kiểu / giá trị phổ biến của từng trường",
                        ))
                        .clicked();
                (path, value, table, stats)
            })
            .inner;
        let edit_cmd = self.edit_buttons(ui);
        let Some(doc) = self.doc.as_mut() else { return };
        ui.add_space(4.0);
        ui.separator();
        section(ui, pal, t("GIÁ TRỊ"));
        match doc.detail() {
            Some(detail) => {
                if let Some(note) = &detail.note {
                    ui.label(RichText::new(note).color(pal.warn));
                }
                show_detail_text(ui, pal, &detail.text);
            }
            None => {
                let hint = t("Nhóm dải chỉ gom các phần tử để duyệt nhanh — bung ra rồi chọn một phần tử để xem giá trị.");
                ui.label(RichText::new(hint).color(pal.muted));
            }
        }
        let ctx = ui.ctx().clone();
        if copy_path {
            self.run(Command::CopyPath, &ctx);
        }
        if copy_value {
            self.run(Command::CopyValue, &ctx);
        }
        if table {
            self.run(Command::ToggleTable, &ctx);
        }
        if stats {
            self.run(Command::Stats, &ctx);
        }
        if let Some(cmd) = edit_cmd {
            self.run(cmd, &ctx);
        }
    }

    /// Hàng nút sửa của panel chi tiết; trả lệnh được bấm.
    fn edit_buttons(&self, ui: &mut Ui) -> Option<Command> {
        let buttons = [
            (
                Command::Edit(EditKind::Value),
                t("Sửa"),
                t("Sửa giá trị (F2)"),
            ),
            (
                Command::Edit(EditKind::Key),
                t("Đổi tên khoá"),
                t("Đổi tên khoá"),
            ),
            (
                Command::Edit(EditKind::InsertAfter),
                t("Thêm sau"),
                t("Thêm phần tử phía sau (Insert)"),
            ),
            (
                Command::Edit(EditKind::Append),
                t("Thêm vào cuối"),
                t("Thêm phần tử vào cuối object/mảng này"),
            ),
            (
                Command::Delete,
                t("Xoá"),
                t("Xoá (Delete) — hoàn tác bằng Ctrl+Z"),
            ),
        ];
        let mut picked = None;
        ui.horizontal_wrapped(|ui| {
            for (cmd, label, hint) in buttons {
                let clicked = ui
                    .add_enabled(cmd.enabled(self), Button::new(label))
                    .on_hover_text(hint)
                    .clicked();
                if clicked {
                    picked = Some(cmd);
                }
            }
        });
        picked
    }
}

/// Tiêu đề nhỏ của một mục trong panel chi tiết.
fn section(ui: &mut Ui, pal: &Palette, title: &str) {
    ui.label(RichText::new(title).size(12.0).strong().color(pal.muted));
}

/// Một dòng tiến độ + nút huỷ. Trả `true` nếu bấm huỷ.
fn progress_row<T>(ui: &mut Ui, job: &Job<T>) -> bool {
    ui.horizontal(|ui| {
        let text = format!(
            "{} {:.0}% ({}/s)",
            job.label(),
            job.fraction() * 100.0,
            human_size(job.bytes_per_sec() as u64)
        );
        ui.add(
            ProgressBar::new(job.fraction())
                .text(text)
                .fill(ACCENT.gamma_multiply(0.7))
                .desired_width(ui.available_width() - 70.0),
        );
        ui.button(t("Huỷ")).clicked()
    })
    .inner
}

/// Dữ liệu để vẽ một dòng cây.
struct RowCtx<'a> {
    tree: &'a TreeModel,
    id: NodeId,
    selected: bool,
    height: f32,
    pal: &'a Palette,
}

impl RowCtx<'_> {
    /// Vẽ dòng: cả dòng bấm được (chọn), mũi tên hoặc nhấp đúp để bung/thu.
    fn draw(&self, ui: &mut Ui, actions: &mut Vec<RowAction>) {
        let row = self.tree.row(self.id);
        let size = egui::vec2(ui.available_width(), self.height);
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
        paint_row_background(ui, rect, self.selected, resp.hovered(), self.pal);
        let indent = row.depth.min(MAX_INDENT_LEVELS) as f32 * INDENT;
        let arrow_x = rect.left() + 6.0 + indent;
        let inner = Rect::from_min_max(egui::pos2(arrow_x, rect.top()), rect.max);
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(inner)
                .layout(Layout::left_to_right(Align::Center)),
            |ui| self.contents(ui, &row),
        );
        let on_arrow = resp
            .interact_pointer_pos()
            .is_some_and(|p| p.x >= arrow_x && p.x < arrow_x + ARROW_WIDTH);
        if row.expandable && (resp.double_clicked() || (resp.clicked() && on_arrow)) {
            actions.push(RowAction::Toggle(self.id));
        } else if resp.clicked() {
            actions.push(RowAction::Select(self.id));
        }
    }

    fn contents(&self, ui: &mut Ui, row: &jv_core::RowView) {
        let pal = self.pal;
        let arrow = match (row.expandable, row.expanded) {
            (false, _) => "",
            (true, true) => "▾",
            (true, false) => "▸",
        };
        let arrow = RichText::new(arrow).monospace().color(pal.muted);
        ui.add_sized([ARROW_WIDTH, self.height], plain(arrow));
        if row.depth > MAX_INDENT_LEVELS {
            ui.add(plain(
                RichText::new(format!("⋯{} ", row.depth)).color(pal.muted),
            ));
        }
        let label = match row.kind {
            RowKind::Group => RichText::new(&row.label).italics().color(pal.muted),
            RowKind::Value(_) => RichText::new(&row.label).color(pal.key),
        };
        ui.add(plain(label));
        if let RowKind::Value(kind) = row.kind {
            ui.add_space(10.0);
            let preview = RichText::new(&row.preview)
                .monospace()
                .color(kind_color(pal, kind));
            ui.add(plain(preview).truncate());
        }
    }
}

/// Nhãn chỉ để hiển thị: không chọn được chữ, không nhận click (dòng cha nhận).
fn plain(text: RichText) -> Label {
    Label::new(text).selectable(false).sense(Sense::hover())
}

fn show_detail_text(ui: &mut Ui, pal: &Palette, text: &str) {
    let shown = &text[..text.floor_char_boundary(MAX_DETAIL_CHARS)];
    if shown.len() < text.len() {
        let note = tr!(
            "Chỉ hiển thị {0} đầu của bản pretty-print.",
            human_size(shown.len() as u64)
        );
        ui.label(RichText::new(note).color(pal.warn));
    }
    ScrollArea::both().auto_shrink(false).show(ui, |ui| {
        let mut view = shown;
        ui.add(
            TextEdit::multiline(&mut view)
                .code_editor()
                .desired_width(f32::INFINITY),
        );
    });
}

/// Nền một dòng danh sách (cây, bảng kết quả): dòng chọn có vạch nhấn bên trái.
pub(crate) fn paint_row_background(
    ui: &Ui,
    rect: Rect,
    selected: bool,
    hovered: bool,
    pal: &Palette,
) {
    let painter = ui.painter();
    if selected {
        painter.rect_filled(rect, 0.0, pal.row_selected);
        let bar = Rect::from_min_size(rect.min, egui::vec2(3.0, rect.height()));
        painter.rect_filled(bar, 0.0, ACCENT);
    } else if hovered {
        painter.rect_filled(rect, 0.0, pal.row_hover);
    }
}

/// Màu chữ theo kiểu giá trị.
pub(crate) fn kind_color(pal: &Palette, kind: ValueKind) -> Color32 {
    match kind {
        ValueKind::String => pal.string,
        ValueKind::Number => pal.number,
        ValueKind::Bool | ValueKind::Null => pal.literal,
        ValueKind::Object | ValueKind::Array => pal.muted,
    }
}

fn kind_name(kind: ValueKind) -> &'static str {
    match kind {
        ValueKind::Object => "object",
        ValueKind::Array => "array",
        ValueKind::String => "string",
        ValueKind::Number => "number",
        ValueKind::Bool => "bool",
        ValueKind::Null => "null",
    }
}

/// Logo chữ "c16an": "c16" theo màu thương hiệu của chế độ, "an" cam.
pub fn brand(ui: &mut Ui, pal: &Palette) {
    let gap = ui.spacing().item_spacing.x;
    ui.spacing_mut().item_spacing.x = 0.0;
    ui.label(RichText::new("c16").strong().color(pal.brand));
    ui.label(RichText::new("an").strong().color(ACCENT));
    ui.spacing_mut().item_spacing.x = gap;
}

/// Lớp phủ khi đang kéo file qua cửa sổ: báo "thả để mở".
fn drop_overlay(ctx: &egui::Context) {
    if ctx.input(|i| i.raw.hovered_files.is_empty()) {
        return;
    }
    let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("drop-overlay"));
    let painter = ctx.layer_painter(layer);
    let rect = ctx.content_rect().shrink(8.0);
    painter.rect_filled(rect, 8.0, Color32::from_black_alpha(160));
    painter.rect_stroke(
        rect,
        8.0,
        Stroke::new(2.0, ACCENT),
        egui::StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        t("Thả file để mở"),
        egui::FontId::proportional(24.0),
        Color32::WHITE,
    );
}
