//! Xem mảng đang chọn dạng bảng (Ctrl+T) và xuất CSV.
//!
//! Dựng bảng (lấy mẫu cột, lập checkpoint cho mảng lớn) ở luồng nền; bảng thay chỗ cây ở giữa
//! cửa sổ, dòng ảo hoá. Nhấp một dòng để chọn phần tử đó (panel chi tiết hiện nội dung).

use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{self, Align, Align2, Button, Layout, RichText, ScrollArea, Sense, Ui};
use jv_core::preview::group_digits;
use jv_core::table::{self, Cell, Table};
use jv_core::{ChildEntry, JvError, ValueKind};

use crate::app::{file_name, JvApp};
use crate::job::Job;
use crate::theme::Palette;
use crate::tools::Task;
use crate::view::{kind_color, paint_row_background};

/// Số ký tự tối đa hiện trong một ô.
const CELL_CHARS: usize = 80;
/// Độ rộng cột tối thiểu (ký tự, đủ cho số 10 chữ số).
const MIN_CHARS: usize = 10;
/// Độ rộng cột tối đa (px).
const MAX_WIDTH: f32 = 320.0;
/// Khoảng đệm hai bên chữ trong ô.
const PAD: f32 = 8.0;
/// Độ rộng thanh cuộn dọc (px).
const SCROLLBAR: f32 = 14.0;

/// Các dòng đã đọc cho vùng đang thấy.
type Rows = Vec<(ChildEntry, Vec<Cell>)>;

/// Bảng đang mở.
pub struct TableView {
    /// JSONPath của mảng.
    pub path: String,
    /// Mảng đang xem.
    pub array: ChildEntry,
    /// Đang dựng ở luồng nền.
    pub job: Option<Job<Table>>,
    /// Bảng đã dựng.
    pub table: Option<Arc<Table>>,
    /// Độ rộng các cột (px), phần tử đầu là cột số thứ tự.
    widths: Vec<f32>,
    /// Dòng đầu đang thấy.
    top: u64,
    /// Số dòng thấy được ở frame trước.
    visible: u64,
    /// Phần cuộn bánh xe chưa đủ một dòng (px).
    wheel: f32,
    /// Độ rộng cột đã tính theo cả nội dung các dòng đầu.
    measured: bool,
    cache: Option<(Range<u64>, Rows)>,
    /// Phần tử đang chọn (thứ tự trong mảng).
    pub selected: Option<u64>,
}

impl JvApp {
    /// Mở bảng cho mảng đang chọn; đang mở thì đóng (về cây).
    pub fn toggle_table(&mut self, notify: impl Fn() + Send + 'static) {
        if self.table.take().is_some() {
            return;
        }
        let Some(doc) = &self.doc else { return };
        let Some(entry) = doc.selected_entry().filter(|e| e.kind == ValueKind::Array) else {
            self.set_status("Chọn một mảng (array) để xem dạng bảng.", true);
            return;
        };
        let nav = doc.tree().shared_navigator();
        let path = doc.selected_path();
        let label = format!("Đang dựng bảng {path}");
        let job = Job::spawn(label, 0, notify, move |_, _| {
            let table = Table::new(&nav, &entry)?;
            // Lập checkpoint ở đây để cuộn tới dòng xa trên luồng UI không bị khựng.
            if let Some(c) = nav.container_of(&entry) {
                nav.checkpoints(c)?;
            }
            Ok(table)
        });
        self.table = Some(TableView {
            path,
            array: entry,
            job: Some(job),
            table: None,
            widths: Vec::new(),
            top: 0,
            visible: 1,
            wheel: 0.0,
            measured: false,
            cache: None,
            selected: None,
        });
    }

    /// Nhận bảng dựng xong (gọi mỗi frame).
    pub fn poll_table(&mut self) {
        let Some(view) = self.table.as_mut() else {
            return;
        };
        match view.job.as_mut().and_then(Job::poll) {
            None => {}
            Some(Ok(table)) => {
                view.job = None;
                let msg = format!(
                    "Bảng {} · {} dòng × {} cột",
                    view.path,
                    group_digits(table.rows()),
                    table.columns().len()
                );
                view.table = Some(Arc::new(table));
                self.set_status(&msg, false);
            }
            Some(Err(e)) => {
                self.table = None;
                if !matches!(e, JvError::Cancelled) {
                    self.set_status(&format!("Lỗi: {e}"), true);
                }
            }
        }
    }

    /// Hộp thoại chọn nơi lưu rồi xuất bảng đang mở ra CSV ở luồng nền.
    pub fn export_csv(&mut self, ctx: &egui::Context) {
        let (Some(doc), Some(table)) =
            (&self.doc, self.table.as_ref().and_then(|v| v.table.clone()))
        else {
            return;
        };
        let input = doc.path().to_path_buf();
        let mut dialog = rfd::FileDialog::new()
            .add_filter("CSV", &["csv"])
            .set_file_name(file_name(&table::csv_path(&input)));
        if let Some(dir) = input.parent() {
            dialog = dialog.set_directory(dir);
        }
        if let Some(out) = dialog.save_file() {
            self.start_csv(out, table, ctx);
        }
    }

    /// Xuất `table` ra `out` ở luồng nền.
    pub fn start_csv(&mut self, out: PathBuf, table: Arc<Table>, ctx: &egui::Context) {
        if let Some(doc) = &self.doc {
            if let Err(e) = jv_core::output::ensure_distinct(doc.path(), &out) {
                self.set_status(&format!("Lỗi: {e}"), true);
                return;
            }
        }
        let ctx = ctx.clone();
        self.start_tool(Task::Csv(out, table), move || ctx.request_repaint());
    }

    /// Bảng ở giữa cửa sổ (thay cây).
    pub fn table_panel(&mut self, ui: &mut Ui, pal: &Palette) {
        let (Some(view), Some(doc)) = (self.table.as_mut(), self.doc.as_ref()) else {
            return;
        };
        let mut picked = None;
        let mut close = false;
        let mut export = false;
        let mut stats = false;
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("Bảng {}", view.path)).strong());
            if let Some(t) = &view.table {
                let size = format!(
                    "{} dòng × {} cột",
                    group_digits(t.rows()),
                    t.columns().len()
                );
                ui.label(RichText::new(size).color(pal.muted));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                close = ui.button("Về cây").on_hover_text("Ctrl+T").clicked();
                stats = ui
                    .button("Thống kê")
                    .on_hover_text("Đếm có / thiếu / kiểu / giá trị phổ biến của từng cột")
                    .clicked();
                export = ui
                    .add_enabled(view.table.is_some(), Button::new("Xuất CSV…"))
                    .on_hover_text("UTF-8 có BOM, mở thẳng bằng Excel")
                    .clicked();
            });
        });
        if let Some(t) = view.table.clone() {
            for w in table::warnings(&t) {
                ui.label(
                    RichText::new(format!("Lưu ý: {w}"))
                        .small()
                        .color(pal.muted),
                );
            }
            ui.separator();
            match grid(ui, view, &t, doc.tree().navigator(), pal) {
                Ok(p) => picked = p,
                Err(e) => self.set_status(&format!("Lỗi: {e}"), true),
            }
        } else {
            ui.separator();
            ui.label(RichText::new("Đang dựng bảng…").color(pal.muted));
        }
        if close {
            self.table = None;
        } else if export {
            self.export_csv(&ui.ctx().clone());
        } else if stats {
            self.run(crate::command::Command::Stats, &ui.ctx().clone());
        } else if let Some(entry) = picked {
            self.pick_row(entry);
        }
    }

    /// Chọn phần tử `entry` của bảng (cây và panel chi tiết theo nó).
    pub fn pick_row(&mut self, entry: ChildEntry) {
        let (Some(view), Some(doc)) = (self.table.as_mut(), self.doc.as_mut()) else {
            return;
        };
        view.selected = Some(entry.index);
        let msg = match doc.reveal(entry.value.start) {
            Ok(_) => (
                format!("Dòng {} · {}", entry.index, doc.selected_path()),
                false,
            ),
            Err(e) => (format!("Lỗi: {e}"), true),
        };
        self.set_status(&msg.0, msg.1);
    }
}

/// Lưới dòng × cột; trả phần tử được nhấp.
///
/// Cuộn dọc theo chỉ số dòng (`u64`) với thanh cuộn riêng, không dùng `ScrollArea` dọc: toạ độ
/// `f32` của egui chỉ chính xác tới ~16,7 triệu px (~760.000 dòng), mảng hàng chục triệu
/// phần tử sẽ cuộn lệch. Cuộn ngang vẫn dùng `ScrollArea`.
fn grid(
    ui: &mut Ui,
    view: &mut TableView,
    table: &Table,
    nav: &jv_core::Navigator,
    pal: &Palette,
) -> jv_core::Result<Option<ChildEntry>> {
    let mono = egui::TextStyle::Monospace.resolve(ui.style());
    if !view.measured {
        let sample = view.cache.as_ref().map(|(_, rows)| rows.as_slice());
        view.widths = column_widths(ui, table, sample, &mono);
        view.measured = sample.is_some();
    }
    ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
    let row_height = ui.spacing().interact_size.y + 2.0;
    let area = ui.available_rect_before_wrap();
    let bar = egui::Rect::from_min_max(egui::pos2(area.right() - SCROLLBAR, area.top()), area.max);
    let body = area.with_max_x(bar.left());
    // Hàng tiêu đề + thanh cuộn ngang chiếm phần còn lại.
    let visible = ((body.height() - 2.0 * row_height) / row_height)
        .floor()
        .max(1.0) as u64;
    view.visible = visible;
    view.scroll_by_wheel(ui, body, row_height);
    view.clamp_top();
    let mut picked = None;
    let mut error = None;
    ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
        let total_width = view.widths.iter().sum::<f32>();
        ScrollArea::horizontal().auto_shrink(false).show(ui, |ui| {
            header(ui, table, &view.widths, total_width, row_height, pal);
            let range = view.top..(view.top + visible).min(table.rows());
            if view.cache.as_ref().is_none_or(|(r, _)| *r != range) {
                match table.rows_range(nav, range.clone(), CELL_CHARS) {
                    Ok(data) => view.cache = Some((range, data)),
                    Err(e) => error = Some(e),
                }
            }
            let Some((_, data)) = &view.cache else { return };
            for (entry, cells) in data {
                let size = egui::vec2(total_width, row_height);
                let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
                let selected = view.selected == Some(entry.index);
                paint_row_background(ui, rect, selected, resp.hovered(), pal);
                let index = (group_digits(entry.index), pal.muted);
                let texts = cells.iter().map(|c| {
                    (
                        c.text.clone(),
                        c.kind.map_or(pal.muted, |k| kind_color(pal, k)),
                    )
                });
                paint_cells(
                    ui,
                    rect,
                    &view.widths,
                    std::iter::once(index).chain(texts),
                    &mono,
                );
                if resp.clicked() {
                    picked = Some(*entry);
                }
            }
        });
    });
    ui.scope_builder(egui::UiBuilder::new().max_rect(bar), |ui| {
        view.scrollbar(ui, table.rows());
    });
    ui.advance_cursor_after_rect(area);
    error.map_or(Ok(picked), Err)
}

impl TableView {
    /// Dòng đầu lớn nhất còn lấp đầy vùng nhìn.
    fn max_top(&self) -> u64 {
        let rows = self.table.as_ref().map_or(0, |t| t.rows());
        rows.saturating_sub(self.visible)
    }

    fn clamp_top(&mut self) {
        self.top = self.top.min(self.max_top());
    }

    /// Bánh xe chuột trên lưới: dời `top` theo số dòng (cộng dồn phần lẻ).
    fn scroll_by_wheel(&mut self, ui: &mut Ui, body: egui::Rect, row_height: f32) {
        if !ui.rect_contains_pointer(body) {
            return;
        }
        // Lấy luôn phần cuộn dọc để `ScrollArea` ngang không dùng nó.
        self.wheel += ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta.y));
        let steps = (self.wheel / row_height).trunc();
        self.wheel -= steps * row_height;
        self.top = shift(self.top, -(steps as i64));
    }

    /// Thanh cuộn dọc: kéo được tới mọi dòng, kể cả mảng hàng chục triệu phần tử.
    fn scrollbar(&mut self, ui: &mut Ui, rows: u64) {
        let max_top = self.max_top();
        if max_top == 0 {
            return;
        }
        ui.spacing_mut().slider_width = ui.available_height();
        // Thanh dọc của egui để giá trị lớn ở trên: dùng `max_top - top`.
        let mut v = (max_top - self.top) as f64;
        let slider = egui::Slider::new(&mut v, 0.0..=max_top as f64)
            .vertical()
            .show_value(false);
        let hint = format!("{} / {} dòng", group_digits(self.top), group_digits(rows));
        if ui.add(slider).on_hover_text(hint).changed() {
            self.top = max_top - (v.round() as u64).min(max_top);
        }
    }

    /// Dời dòng chọn `delta` dòng (dừng ở hai đầu) và cuộn cho nó hiện ra. Trả dòng mới.
    pub fn move_selection(&mut self, delta: i64) -> Option<u64> {
        let last = self.table.as_ref()?.rows().checked_sub(1)?;
        let row = match self.selected {
            Some(cur) => shift(cur, delta),
            // Chưa chọn: ↑ / ↓ chọn dòng đầu đang thấy, còn lại tính từ dòng đó.
            None if delta.abs() == 1 => self.top,
            None => shift(self.top, delta),
        }
        .min(last);
        self.selected = Some(row);
        if row < self.top {
            self.top = row;
        } else if row >= self.top + self.visible {
            self.top = row + 1 - self.visible;
        }
        Some(row)
    }

    /// Số dòng một trang (PageUp / PageDown).
    pub fn page(&self) -> i64 {
        i64::try_from(self.visible.saturating_sub(1).max(1)).unwrap_or(1)
    }
}

/// `n + delta`, bão hoà ở 0 và `u64::MAX`.
fn shift(n: u64, delta: i64) -> u64 {
    if delta < 0 {
        n.saturating_sub(delta.unsigned_abs())
    } else {
        n.saturating_add(delta.unsigned_abs())
    }
}

fn header(ui: &mut Ui, table: &Table, widths: &[f32], width: f32, height: f32, pal: &Palette) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, pal.row_hover);
    let font = egui::TextStyle::Body.resolve(ui.style());
    let names = std::iter::once(("#".to_string(), pal.muted))
        .chain(table.columns().iter().map(|c| (c.clone(), pal.key)));
    paint_cells(ui, rect, widths, names, &font);
}

/// Vẽ các ô của một dòng (ô đầu là cột số thứ tự), mỗi ô cắt theo độ rộng cột `widths`.
fn paint_cells(
    ui: &Ui,
    rect: egui::Rect,
    widths: &[f32],
    cells: impl Iterator<Item = (String, egui::Color32)>,
    font: &egui::FontId,
) {
    let mut x = rect.left();
    for ((text, color), w) in cells.zip(widths) {
        let cell =
            egui::Rect::from_min_max(egui::pos2(x, rect.top()), egui::pos2(x + w, rect.bottom()));
        let clip = cell
            .shrink2(egui::vec2(PAD / 2.0, 0.0))
            .intersect(ui.clip_rect());
        let pos = egui::pos2(x + PAD, rect.center().y);
        ui.painter()
            .with_clip_rect(clip)
            .text(pos, Align2::LEFT_CENTER, text, font.clone(), color);
        x += w;
    }
}

/// Độ rộng mỗi cột: vừa tên cột và nội dung các dòng mẫu, trong khoảng
/// [`MIN_CHARS`] ký tự … [`MAX_WIDTH`] px. Phần tử đầu là cột số thứ tự, vừa số dòng lớn nhất.
fn column_widths(
    ui: &Ui,
    table: &Table,
    sample: Option<&[(ChildEntry, Vec<Cell>)]>,
    mono: &egui::FontId,
) -> Vec<f32> {
    let char_width = ui.fonts_mut(|f| f.glyph_width(mono, '0'));
    let longest = |col: usize| {
        sample
            .unwrap_or_default()
            .iter()
            .map(|(_, cells)| cells[col].text.chars().count())
            .max()
            .unwrap_or(0)
    };
    let width =
        |chars: usize| (chars.max(MIN_CHARS) as f32 * char_width + 2.0 * PAD).min(MAX_WIDTH);
    let last_index = group_digits(table.rows().saturating_sub(1)).chars().count();
    let columns = table.columns().iter().enumerate();
    std::iter::once(width(last_index))
        .chain(columns.map(|(i, c)| width(c.chars().count().max(longest(i)))))
        .collect()
}
