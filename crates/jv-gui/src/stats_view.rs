//! "Thống kê trường": quét cả mảng ở luồng nền, kết quả hiện ở panel dưới — mỗi trường một
//! dòng (có / thiếu / null / kiểu / min–max / số giá trị khác / phổ biến), copy được dạng TSV.

use eframe::egui::{self, Align, Button, Label, Layout, RichText, ScrollArea, Ui};
use jv_core::preview::group_digits;
use jv_core::stats::{self, Profile, HEADER};
use jv_core::{ChildEntry, JvError, ValueKind};

use crate::app::JvApp;
use crate::job::Job;
use crate::theme::Palette;

/// Tiêu đề cột hiển thị (cùng thứ tự [`HEADER`]).
const LABELS: [&str; HEADER.len()] = [
    "Trường",
    "Có",
    "Thiếu",
    "Null",
    "Kiểu",
    "Nhỏ nhất",
    "Lớn nhất",
    "Độ dài",
    "Số giá trị khác",
    "Phổ biến",
];
/// Cột "Kiểu" (tô màu cảnh báo khi trường lẫn nhiều kiểu).
const KIND_COL: usize = 4;
/// Độ rộng cột tối đa (ký tự); cột cuối (phổ biến) không giới hạn.
const MAX_CHARS: usize = 40;
/// Khoảng đệm sau mỗi cột (px).
const GAP: f32 = 12.0;

/// Một dòng đã dựng sẵn: ô chữ + trường lẫn kiểu.
type Line = ([String; HEADER.len()], bool);

/// Panel thống kê của một mảng.
pub struct StatsView {
    /// JSONPath của mảng.
    pub path: String,
    /// Đang quét ở luồng nền.
    pub job: Option<Job<Profile>>,
    /// Số phần tử và các dòng đã dựng khi quét xong.
    done: Option<(Profile, Vec<Line>)>,
    /// Độ rộng các cột (px), tính ở frame đầu sau khi xong.
    widths: Vec<f32>,
}

impl StatsView {
    /// Kết quả, nếu đã quét xong.
    pub fn profile(&self) -> Option<&Profile> {
        self.done.as_ref().map(|(p, _)| p)
    }
}

impl JvApp {
    /// Mảng sẽ thống kê: mảng của bảng đang mở, nếu không thì nút đang chọn (nếu là mảng).
    pub fn stats_target(&self) -> Option<(ChildEntry, String)> {
        if let Some(view) = &self.table {
            return Some((view.array, view.path.clone()));
        }
        let doc = self.doc.as_ref()?;
        let entry = doc
            .selected_entry()
            .filter(|e| e.kind == ValueKind::Array)?;
        Some((entry, doc.selected_path()))
    }

    /// Bắt đầu thống kê mảng [`Self::stats_target`] (thay kết quả cũ, nếu có).
    pub fn start_stats(&mut self, notify: impl Fn() + Send + 'static) {
        let (Some(doc), Some((entry, path))) = (&self.doc, self.stats_target()) else {
            self.set_status("Chọn một mảng (array) để thống kê.", true);
            return;
        };
        let nav = doc.tree().shared_navigator();
        let total = entry.value.end - entry.value.start;
        let label = format!("Đang thống kê {path}");
        let job = Job::spawn(label, total, notify, move |progress, cancel| {
            stats::profile(&nav, &entry, progress, cancel)
        });
        self.stats = Some(StatsView {
            path,
            job: Some(job),
            done: None,
            widths: Vec::new(),
        });
    }

    /// Nhận kết quả thống kê (gọi mỗi frame).
    pub fn poll_stats(&mut self) {
        let Some(view) = self.stats.as_mut() else {
            return;
        };
        match view.job.as_mut().and_then(Job::poll) {
            None => {}
            Some(Ok(profile)) => {
                let secs = view.job.take().map_or(0.0, |j| j.elapsed().as_secs_f64());
                let msg = format!(
                    "Thống kê {} · {} phần tử × {} trường · {secs:.1} giây",
                    view.path,
                    group_digits(profile.rows),
                    profile.fields.len()
                );
                let lines = profile
                    .fields
                    .iter()
                    .map(|f| (f.cells(profile.rows), f.mixed_kinds()))
                    .collect();
                view.done = Some((profile, lines));
                self.set_status(&msg, false);
            }
            Some(Err(e)) => {
                self.stats = None;
                if !matches!(e, JvError::Cancelled) {
                    self.set_status(&format!("Lỗi: {e}"), true);
                }
            }
        }
    }

    /// Panel kết quả thống kê.
    pub fn stats_panel(&mut self, ui: &mut Ui, pal: &Palette) {
        let Some(view) = self.stats.as_mut() else {
            return;
        };
        let mut close = false;
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("Thống kê {}", view.path)).strong());
            if let Some(p) = view.profile() {
                let size = format!(
                    "{} phần tử × {} trường",
                    group_digits(p.rows),
                    p.fields.len()
                );
                ui.label(RichText::new(size).color(pal.muted));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                close = ui.button("Đóng").clicked();
                let copy = ui.add_enabled(view.done.is_some(), Button::new("Copy bảng"));
                if copy
                    .on_hover_text("Copy dạng TSV, dán thẳng vào Excel")
                    .clicked()
                {
                    if let Some(p) = view.profile() {
                        ui.ctx().copy_text(p.to_tsv());
                    }
                }
            });
        });
        notes(ui, view, pal);
        ui.separator();
        match &view.done {
            Some((_, lines)) => {
                if view.widths.is_empty() {
                    view.widths = column_widths(ui, lines);
                }
                stats_grid(ui, lines, &view.widths, pal);
            }
            None => {
                ui.label(RichText::new("Đang thống kê…").color(pal.muted));
            }
        }
        if close {
            self.stats = None;
        }
    }
}

/// Ghi chú dưới tiêu đề: số đếm xấp xỉ, trường bị bỏ.
fn notes(ui: &mut Ui, view: &StatsView, pal: &Palette) {
    let Some(p) = view.profile() else { return };
    let mut notes = Vec::new();
    if p.fields.iter().any(|f| !f.distinct().1) {
        notes.push(format!(
            "trường có hơn {} giá trị khác nhau: số đếm phổ biến là cận dưới (≈)",
            stats::TRACKED
        ));
    }
    if p.capped {
        notes.push(format!(
            "chỉ thống kê {} trường đầu",
            jv_core::table::MAX_COLUMNS
        ));
    }
    if p.fields.iter().any(|f| f.mixed_kinds()) {
        notes.push("cột Kiểu tô màu: trường lẫn nhiều kiểu giá trị".into());
    }
    for n in notes {
        let text = RichText::new(format!("Lưu ý: {n}"))
            .small()
            .color(pal.muted);
        ui.label(text);
    }
}

/// Độ rộng các cột theo nội dung dài nhất (giới hạn [`MAX_CHARS`], trừ cột cuối).
fn column_widths(ui: &Ui, lines: &[Line]) -> Vec<f32> {
    let mono = egui::TextStyle::Monospace.resolve(ui.style());
    let char_width = ui.fonts_mut(|f| f.glyph_width(&mono, '0'));
    let last = HEADER.len() - 1;
    (0..HEADER.len())
        .map(|col| {
            let longest = lines
                .iter()
                .map(|(cells, _)| cells[col].chars().count())
                .chain(std::iter::once(LABELS[col].chars().count()))
                .max()
                .unwrap_or(0);
            let chars = if col == last {
                longest
            } else {
                longest.min(MAX_CHARS)
            };
            chars as f32 * char_width + GAP
        })
        .collect()
}

/// Bảng thống kê: tiêu đề cố định, các dòng cuộn được hai chiều.
fn stats_grid(ui: &mut Ui, lines: &[Line], widths: &[f32], pal: &Palette) {
    let row_height = ui.spacing().interact_size.y;
    ScrollArea::both().auto_shrink(false).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let header = LABELS.map(|l| RichText::new(l).strong());
        row(ui, header, widths, row_height);
        ui.separator();
        for (cells, mixed) in lines {
            let texts = std::array::from_fn(|col| {
                let text = RichText::new(&cells[col]).monospace();
                match col {
                    0 => text.color(pal.key),
                    KIND_COL if *mixed => text.color(pal.warn),
                    _ => text,
                }
            });
            row(ui, texts, widths, row_height);
        }
    });
}

/// Một dòng: mỗi ô rộng đúng `widths[i]`, chữ dài bị cắt (di chuột xem đủ).
fn row(ui: &mut Ui, texts: [RichText; HEADER.len()], widths: &[f32], height: f32) {
    ui.horizontal(|ui| {
        for (text, &w) in texts.into_iter().zip(widths) {
            let size = egui::vec2(w, height);
            ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
                ui.set_min_width(w);
                ui.add(Label::new(text).truncate());
            });
        }
    });
}
