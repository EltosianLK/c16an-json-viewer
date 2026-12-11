//! "Thống kê trường": quét cả mảng ở luồng nền, kết quả hiện ở panel dưới — mỗi trường một
//! dòng (có / thiếu / null / kiểu / min–max / số giá trị khác / phổ biến), copy được dạng TSV.

use eframe::egui::{self, Align, Button, Color32, Label, Layout, RichText, ScrollArea, Ui};
use jv_core::preview::group_digits;
use jv_core::stats::{self, Profile, HEADER};
use jv_core::{ChildEntry, JvError, ValueKind};

use crate::app::JvApp;
use crate::job::Job;
use crate::theme::Palette;
use jv_core::i18n::{k, t};
#[allow(unused_imports)]
use jv_core::tr;

/// Tiêu đề cột hiển thị (cùng thứ tự [`HEADER`]).
const LABELS: [&str; HEADER.len()] = [
    k("Trường"),
    k("Có"),
    k("Thiếu"),
    "Null",
    k("Kiểu"),
    k("Nhỏ nhất"),
    k("Lớn nhất"),
    k("Độ dài"),
    k("Số giá trị khác"),
    k("Phổ biến"),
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
    /// Tính lại độ rộng cột ở frame sau (đổi ngôn ngữ thì tiêu đề dài ngắn khác).
    pub fn reset_widths(&mut self) {
        self.widths.clear();
    }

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
            self.set_status(t("Chọn một mảng (array) để thống kê."), true);
            return;
        };
        let nav = doc.tree().shared_navigator();
        let total = entry.value.end - entry.value.start;
        let label = tr!("Đang thống kê {0}", path);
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
                let msg = tr!(
                    "Thống kê {0} · {1} phần tử × {2} trường · {3} giây",
                    view.path,
                    group_digits(profile.rows),
                    profile.fields.len(),
                    format!("{secs:.1}")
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
                    self.set_status(&tr!("Lỗi: {0}", e), true);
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
            ui.label(RichText::new(tr!("Thống kê {0}", view.path)).strong());
            if let Some(p) = view.profile() {
                let size = tr!(
                    "{0} phần tử × {1} trường",
                    group_digits(p.rows),
                    p.fields.len()
                );
                ui.label(RichText::new(size).color(pal.muted));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                close = ui.button(t("Đóng")).clicked();
                let copy = ui.add_enabled(view.done.is_some(), Button::new(t("Copy bảng")));
                if copy
                    .on_hover_text(t("Copy dạng TSV, dán thẳng vào Excel"))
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
                ui.label(RichText::new(t("Đang thống kê…")).color(pal.muted));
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
        notes.push(tr!(
            "trường có hơn {0} giá trị khác nhau: số đếm phổ biến là cận dưới (≈)",
            stats::TRACKED
        ));
    }
    if p.capped {
        notes.push(tr!(
            "chỉ thống kê {0} trường đầu",
            jv_core::table::MAX_COLUMNS
        ));
    }
    if p.fields.iter().any(|f| f.mixed_kinds()) {
        notes.push(t("cột Kiểu tô màu: trường lẫn nhiều kiểu giá trị").into());
    }
    for n in notes {
        let text = RichText::new(tr!("Lưu ý: {0}", n)).small().color(pal.muted);
        ui.label(text);
    }
}

/// Độ rộng các cột theo nội dung dài nhất (giới hạn [`MAX_CHARS`] chữ số, trừ cột cuối).
fn column_widths(ui: &Ui, lines: &[Line]) -> Vec<f32> {
    // Đo bằng layout thật: chữ Hàn / Trung rộng gấp đôi chữ Latin.
    let mono = egui::TextStyle::Monospace.resolve(ui.style());
    let body = egui::TextStyle::Body.resolve(ui.style());
    let last = HEADER.len() - 1;
    ui.fonts_mut(|f| {
        let max = MAX_CHARS as f32 * f.glyph_width(&mono, '0');
        let mut widths = Vec::with_capacity(HEADER.len());
        for col in 0..HEADER.len() {
            let label = t(LABELS[col]).to_string();
            let mut w = f
                .layout_no_wrap(label, body.clone(), Color32::WHITE)
                .size()
                .x;
            for (cells, _) in lines {
                let cell = f.layout_no_wrap(cells[col].clone(), mono.clone(), Color32::WHITE);
                w = w.max(cell.size().x);
            }
            widths.push(if col == last { w } else { w.min(max) } + GAP);
        }
        widths
    })
}

/// Bảng thống kê: tiêu đề cố định, các dòng cuộn được hai chiều.
fn stats_grid(ui: &mut Ui, lines: &[Line], widths: &[f32], pal: &Palette) {
    let row_height = ui.spacing().interact_size.y;
    ScrollArea::both().auto_shrink(false).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let header = LABELS.map(|l| RichText::new(t(l)).strong());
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
