//! Phần vẽ giao diện (lớp mỏng): thanh công cụ, tiến độ, cây ảo hoá, panel chi tiết, trạng thái.

use eframe::egui::{
    self, Align, CentralPanel, Color32, Key, Label, Layout, Panel, ProgressBar, RichText,
    ScrollArea, Sense, TextEdit, Ui, ViewportCommand,
};
use jv_core::preview::{group_digits, human_size};
use jv_core::{NodeId, RowKind, TreeModel, ValueKind};

use crate::app::{file_name, JvApp, APP_NAME};
use crate::job::Job;

/// Độ thụt mỗi cấp (px).
const INDENT: f32 = 14.0;
/// Số cấp thụt tối đa; sâu hơn hiển thị `⋯N` để cây lồng 100.000 cấp vẫn đọc được.
const MAX_INDENT_LEVELS: u32 = 48;
/// Số ký tự tối đa hiển thị trong panel chi tiết (layout văn bản lớn rất tốn).
const MAX_DETAIL_CHARS: usize = 256 << 10;

/// Màu theo loại giá trị (nền tối).
const KEY_COLOR: Color32 = Color32::from_rgb(130, 170, 255);
const STRING_COLOR: Color32 = Color32::from_rgb(152, 195, 121);
const NUMBER_COLOR: Color32 = Color32::from_rgb(209, 154, 102);
const LITERAL_COLOR: Color32 = Color32::from_rgb(198, 120, 221);
const CONTAINER_COLOR: Color32 = Color32::from_rgb(150, 150, 150);
const ERROR_COLOR: Color32 = Color32::from_rgb(240, 100, 100);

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
        let ctx = ui.ctx().clone();
        self.poll_jobs();
        self.handle_input(&ctx);
        self.update_title(&ctx);
        Panel::top("toolbar").show(ui, |ui| self.toolbar(ui));
        if self.loading.is_some() || self.search.job.is_some() {
            Panel::top("progress").show(ui, |ui| self.progress(ui));
        }
        Panel::bottom("status").show(ui, |ui| self.status_bar(ui));
        if self.doc.is_some() {
            Panel::right("detail")
                .resizable(true)
                .default_size(420.0)
                .show(ui, |ui| self.detail_panel(ui));
        }
        CentralPanel::default().show(ui, |ui| self.tree_panel(ui));
    }

    fn update_title(&mut self, ctx: &egui::Context) {
        let title = self.doc.as_ref().map_or_else(
            || APP_NAME.to_string(),
            |d| format!("{} — {APP_NAME}", file_name(d.path())),
        );
        if title != self.title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }

    fn toolbar(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        ui.horizontal(|ui| {
            brand(ui);
            if ui.button("Mở file").on_hover_text("Ctrl+O").clicked() {
                self.open_dialog(&ctx);
            }
            if let Some(doc) = &self.doc {
                ui.label(format!(
                    "{} · {} · {} container",
                    file_name(doc.path()),
                    human_size(doc.len()),
                    group_digits(doc.container_count() as u64)
                ));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let next = ui.button("Tiếp").on_hover_text("F3").clicked();
                let edit = ui.add(
                    TextEdit::singleline(&mut self.search.query)
                        .hint_text("Tìm chuỗi (Ctrl+F)")
                        .desired_width(240.0),
                );
                if std::mem::take(&mut self.focus_search) {
                    edit.request_focus();
                }
                let entered = edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if next || entered {
                    let repaint = ctx.clone();
                    self.start_search(move || repaint.request_repaint());
                }
            });
        });
    }

    fn progress(&mut self, ui: &mut Ui) {
        let mut cancel = false;
        if let Some(job) = &self.loading {
            cancel |= progress_row(ui, job);
        }
        if let Some((job, _)) = &self.search.job {
            cancel |= progress_row(ui, job);
        }
        if cancel {
            self.cancel_jobs();
        }
    }

    fn status_bar(&mut self, ui: &mut Ui) {
        let mut text = RichText::new(&self.status.text);
        if self.status.error {
            text = text.color(ERROR_COLOR);
        }
        ui.add(Label::new(text).truncate());
    }

    fn tree_panel(&mut self, ui: &mut Ui) {
        let Some(doc) = self.doc.as_mut() else {
            ui.centered_and_justified(|ui| ui.label("Chưa mở file."));
            return;
        };
        let row_height = ui.spacing().interact_size.y;
        let row_step = row_height + ui.spacing().item_spacing.y;
        let total = doc.rows().len();
        let mut area = ScrollArea::vertical().auto_shrink(false);
        if let Some(target) = doc.take_scroll_target() {
            let (first, count) = self.viewport_rows;
            if target < first || target + 1 >= first + count {
                let top = target.saturating_sub(count / 2);
                area = area.vertical_scroll_offset(top as f32 * row_step);
            }
        }
        let mut actions = Vec::new();
        let output = area.show_rows(ui, row_height, total, |ui, range| {
            let ids = doc.rows()[range.clone()].to_vec();
            let selected = doc.selected();
            for id in ids {
                draw_row(ui, doc.tree(), id, id == selected, &mut actions);
            }
            range
        });
        self.viewport_rows = (output.inner.start, output.inner.len());
        for action in actions {
            let result = match action {
                RowAction::Select(id) => {
                    doc.select(id);
                    Ok(())
                }
                RowAction::Toggle(id) => doc.toggle(id),
            };
            if let Err(e) = result {
                self.status.text = format!("Lỗi: {e}");
                self.status.error = true;
            }
        }
    }

    fn detail_panel(&mut self, ui: &mut Ui) {
        let Some(doc) = self.doc.as_mut() else { return };
        let row = doc.tree().row(doc.selected());
        let info = match (doc.selected_raw(), row.kind) {
            (Some(raw), RowKind::Value(kind)) => {
                format!(
                    "Kiểu: {} · {}",
                    kind_name(kind),
                    human_size(raw.len() as u64)
                )
            }
            _ => format!("Nhóm dải {}", row.label),
        };
        ui.label(RichText::new("Đường dẫn").strong());
        ui.add(Label::new(RichText::new(doc.selected_path()).monospace()).wrap());
        ui.label(info);
        let (copy_path, copy_value) = ui
            .horizontal(|ui| {
                (
                    ui.button("Copy path").clicked(),
                    ui.button("Copy value").clicked(),
                )
            })
            .inner;
        ui.separator();
        if let Some(detail) = doc.detail() {
            if let Some(note) = &detail.note {
                ui.label(RichText::new(note).color(NUMBER_COLOR));
            }
            show_detail_text(ui, &detail.text);
        }
        let ctx = ui.ctx().clone();
        if copy_path {
            self.copy_path(&ctx);
        }
        if copy_value {
            self.copy_value(&ctx);
        }
    }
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
                .desired_width(ui.available_width() - 70.0),
        );
        ui.button("Huỷ").clicked()
    })
    .inner
}

fn draw_row(
    ui: &mut Ui,
    tree: &TreeModel,
    id: NodeId,
    selected: bool,
    actions: &mut Vec<RowAction>,
) {
    let row = tree.row(id);
    ui.horizontal(|ui| {
        ui.add_space(row.depth.min(MAX_INDENT_LEVELS) as f32 * INDENT);
        if row.depth > MAX_INDENT_LEVELS {
            ui.label(RichText::new(format!("⋯{}", row.depth)).weak());
        }
        let arrow = match (row.expandable, row.expanded) {
            (false, _) => " ",
            (true, true) => "▾",
            (true, false) => "▸",
        };
        let arrow = ui.add(Label::new(RichText::new(arrow).monospace()).sense(Sense::click()));
        if arrow.clicked() && row.expandable {
            actions.push(RowAction::Toggle(id));
        }
        let label = match row.kind {
            RowKind::Group => RichText::new(&row.label).italics().color(CONTAINER_COLOR),
            RowKind::Value(_) => RichText::new(&row.label).color(KEY_COLOR),
        };
        let mut responses = vec![ui.selectable_label(selected, label)];
        if let RowKind::Value(kind) = row.kind {
            let preview = RichText::new(&row.preview)
                .monospace()
                .color(kind_color(kind));
            responses.push(ui.add(Label::new(preview).truncate().sense(Sense::click())));
        }
        for r in responses {
            if r.double_clicked() && row.expandable {
                actions.push(RowAction::Toggle(id));
            } else if r.clicked() {
                actions.push(RowAction::Select(id));
            }
        }
    });
}

fn show_detail_text(ui: &mut Ui, text: &str) {
    let shown = &text[..text.floor_char_boundary(MAX_DETAIL_CHARS)];
    if shown.len() < text.len() {
        let note = format!(
            "Chỉ hiển thị {} đầu của bản pretty-print.",
            human_size(shown.len() as u64)
        );
        ui.label(RichText::new(note).color(NUMBER_COLOR));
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

fn kind_color(kind: ValueKind) -> Color32 {
    match kind {
        ValueKind::String => STRING_COLOR,
        ValueKind::Number => NUMBER_COLOR,
        ValueKind::Bool | ValueKind::Null => LITERAL_COLOR,
        ValueKind::Object | ValueKind::Array => CONTAINER_COLOR,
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

/// Logo chữ "c16an" (bản nền tối: "c16" trắng, "an" màu nhấn cam).
fn brand(ui: &mut Ui) {
    const ACCENT: egui::Color32 = egui::Color32::from_rgb(0xE8, 0x91, 0x2D);
    let gap = ui.spacing().item_spacing.x;
    ui.spacing_mut().item_spacing.x = 0.0;
    ui.label(RichText::new("c16").strong().color(egui::Color32::WHITE));
    ui.label(RichText::new("an").strong().color(ACCENT));
    ui.spacing_mut().item_spacing.x = gap;
    ui.separator();
}
