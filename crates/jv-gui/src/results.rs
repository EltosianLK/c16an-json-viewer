//! "Tìm tất cả": tìm ở luồng nền, kết quả đổ dần vào bảng dưới cây; nhấp một dòng
//! (hoặc F3 / Shift+F3) để nhảy tới nút đó.

use std::sync::{Arc, Mutex, PoisonError};

use eframe::egui::text::{LayoutJob, TextWrapping};
use eframe::egui::{self, Align, Button, Layout, RichText, ScrollArea, Sense, Ui};
use jv_core::preview::group_digits;
use jv_core::search::{FindAll, Hit, Query, FIND_ALL_LIMIT};
use jv_core::JvError;

use crate::app::JvApp;
use crate::job::Job;
use crate::theme::Palette;

/// Báo GUI vẽ lại sau mỗi chừng này kết quả (không vẽ lại cho từng kết quả).
const NOTIFY_EVERY: usize = 256;
/// Đường dẫn dài hơn chừng này ký tự chỉ hiện phần đuôi (cây lồng 100.000 cấp).
const MAX_PATH_CHARS: usize = 160;

/// Danh sách kết quả "Tìm tất cả" của một câu tìm.
pub struct Results {
    /// Câu tìm đã chạy.
    pub query: String,
    /// Kết quả đã nhận, theo thứ tự trong file.
    pub hits: Vec<Hit>,
    /// Dòng đang chọn trong bảng.
    pub current: Option<usize>,
    /// Job đang chạy (`None` khi đã xong hoặc đã dừng).
    pub job: Option<Job<FindAll>>,
    /// Đã đạt giới hạn [`FIND_ALL_LIMIT`]: còn kết quả chưa liệt kê.
    pub truncated: bool,
    /// Người dùng đã dừng giữa chừng.
    pub stopped: bool,
    /// Cuộn bảng tới dòng này ở frame kế tiếp.
    scroll_to: Option<usize>,
    /// Luồng nền đẩy kết quả vào đây, luồng UI rút ra mỗi frame.
    inbox: Arc<Mutex<Vec<Hit>>>,
}

impl Results {
    /// Rút các kết quả mới từ luồng nền.
    fn drain(&mut self) {
        let mut inbox = self.inbox.lock().unwrap_or_else(PoisonError::into_inner);
        self.hits.append(&mut inbox);
    }

    /// Dòng tiêu đề bảng, ví dụ `1.234 kết quả cho “KH01”`.
    pub fn header(&self) -> String {
        let n = group_digits(self.hits.len() as u64);
        let q = &self.query;
        if self.job.is_some() {
            format!("Đang tìm… {n} kết quả cho “{q}”")
        } else if self.truncated {
            format!("{n} kết quả đầu tiên cho “{q}” — còn nữa, hãy thu hẹp câu tìm")
        } else if self.stopped {
            format!("{n} kết quả cho “{q}” (đã dừng)")
        } else {
            format!("{n} kết quả cho “{q}”")
        }
    }

    /// Danh sách dạng TSV (dòng, offset, đường dẫn, xem trước) để dán vào Excel.
    pub fn to_tsv(&self) -> String {
        let mut out = String::from("dong\toffset\tduong_dan\txem_truoc\n");
        for h in &self.hits {
            let preview = h.preview.replace(['\t', '\n', '\r'], " ");
            out.push_str(&format!(
                "{}\t{}\t{}\t{preview}\n",
                h.line, h.offset, h.path
            ));
        }
        out
    }

    /// Dừng job (nếu đang chạy), giữ các kết quả đã có.
    pub fn stop(&mut self) -> bool {
        let stopped = self.job.take().is_some();
        self.drain();
        self.stopped |= stopped;
        stopped
    }
}

impl JvApp {
    /// Chạy "Tìm tất cả" cho câu trong ô tìm kiếm (thay danh sách cũ).
    pub fn start_find_all(&mut self, notify: impl Fn() + Send + Sync + 'static) {
        let Some(doc) = &self.doc else { return };
        let query = self.search.query.clone();
        if query.is_empty() {
            return;
        }
        let nav = doc.tree().shared_navigator();
        let parsed = Query::parse(&query);
        let inbox = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&inbox);
        let notify = Arc::new(notify);
        let wake = Arc::clone(&notify);
        let label = format!("Đang tìm tất cả “{query}”");
        let job = Job::spawn(
            label,
            doc.len(),
            move || notify(),
            move |progress, cancel| {
                let mut n = 0usize;
                let mut on_hit = |hit: Hit| {
                    sink.lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .push(hit);
                    n += 1;
                    if n.is_multiple_of(NOTIFY_EVERY) {
                        wake();
                    }
                };
                parsed.find_all(&nav, FIND_ALL_LIMIT, progress, cancel, &mut on_hit)
            },
        );
        self.results = Some(Results {
            query,
            hits: Vec::new(),
            current: None,
            job: Some(job),
            truncated: false,
            stopped: false,
            scroll_to: None,
            inbox,
        });
    }

    /// Nhận kết quả mới / kết thúc job "Tìm tất cả" (gọi mỗi frame).
    pub fn poll_find_all(&mut self) {
        let Some(r) = self.results.as_mut() else {
            return;
        };
        let finished = r.job.as_mut().and_then(Job::poll);
        r.drain();
        let Some(result) = finished else { return };
        r.job = None;
        let status = match result {
            Ok(summary) => {
                r.truncated = summary.truncated;
                (r.header(), r.hits.is_empty())
            }
            Err(JvError::Cancelled) => {
                r.stopped = true;
                (r.header(), false)
            }
            Err(e) => (format!("Lỗi: {e}"), true),
        };
        self.set_status(&status.0, status.1);
    }

    /// F3 / Shift+F3 khi bảng kết quả đang mở cho đúng câu trong ô tìm kiếm.
    pub fn results_active(&self) -> bool {
        self.results
            .as_ref()
            .is_some_and(|r| !r.hits.is_empty() && r.query == self.search.query)
    }

    /// Nhảy tới kết quả kế tiếp (`forward`) hoặc trước đó, quay vòng.
    pub fn step_result(&mut self, forward: bool) {
        let Some(r) = self.results.as_ref().filter(|r| !r.hits.is_empty()) else {
            return;
        };
        let n = r.hits.len();
        let i = match (r.current, forward) {
            (None, true) => 0,
            (None, false) => n - 1,
            (Some(i), true) => (i + 1) % n,
            (Some(i), false) => (i + n - 1) % n,
        };
        self.goto_result(i);
    }

    /// Chọn kết quả thứ `i` trong bảng và mở cây tới nút đó.
    pub fn goto_result(&mut self, i: usize) {
        let (Some(r), Some(doc)) = (self.results.as_mut(), self.doc.as_mut()) else {
            return;
        };
        let Some(hit) = r.hits.get(i) else { return };
        let msg = match doc.reveal(hit.offset) {
            Ok(_) => Ok(format!(
                "Kết quả {}/{} · dòng {} · {}",
                i + 1,
                r.hits.len(),
                hit.line,
                doc.selected_path()
            )),
            Err(e) => Err(format!("Lỗi: {e}")),
        };
        r.current = Some(i);
        r.scroll_to = Some(i);
        match msg {
            Ok(m) => self.set_status(&m, false),
            Err(m) => self.set_status(&m, true),
        }
    }

    /// Bảng kết quả dưới cây.
    pub fn results_panel(&mut self, ui: &mut Ui, pal: &Palette) {
        let Some(r) = self.results.as_mut() else {
            return;
        };
        let mut close = false;
        ui.horizontal(|ui| {
            ui.label(RichText::new(r.header()).strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                close = ui.button("Đóng").clicked();
                let copy = ui.add_enabled(!r.hits.is_empty(), Button::new("Copy danh sách"));
                if copy
                    .on_hover_text("Copy dạng TSV, dán thẳng vào Excel")
                    .clicked()
                {
                    ui.ctx().copy_text(r.to_tsv());
                }
            });
        });
        ui.separator();
        let picked = hit_list(ui, r, pal);
        if close {
            self.results = None;
        } else if let Some(i) = picked {
            self.goto_result(i);
        }
    }
}

/// Danh sách ảo hoá; trả về dòng được nhấp.
fn hit_list(ui: &mut Ui, r: &mut Results, pal: &Palette) -> Option<usize> {
    ui.spacing_mut().item_spacing.y = 0.0;
    let row_height = ui.spacing().interact_size.y + 2.0;
    let mut area = ScrollArea::vertical().auto_shrink(false);
    if let Some(i) = r.scroll_to.take() {
        let visible = (ui.available_height() / row_height).max(1.0);
        let top = (i as f32 - visible / 2.0).max(0.0);
        area = area.vertical_scroll_offset(top * row_height);
    }
    let mut picked = None;
    area.show_rows(ui, row_height, r.hits.len(), |ui, range| {
        for i in range {
            let size = egui::vec2(ui.available_width(), row_height);
            let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
            let fill = if r.current == Some(i) {
                Some(pal.row_selected)
            } else {
                resp.hovered().then_some(pal.row_hover)
            };
            if let Some(fill) = fill {
                ui.painter().rect_filled(rect, 2.0, fill);
            }
            let galley = ui
                .painter()
                .layout_job(hit_line(ui, &r.hits[i], pal, rect.width()));
            let pos = rect.left_center() + egui::vec2(6.0, -galley.size().y / 2.0);
            ui.painter().galley(pos, galley, pal.muted);
            if resp.clicked() {
                picked = Some(i);
            }
        }
    });
    picked
}

/// Một dòng kết quả: `dòng N   $.đường.dẫn   xem trước`, cắt bớt cho vừa `width`.
fn hit_line(ui: &Ui, h: &Hit, pal: &Palette, width: f32) -> LayoutJob {
    let mono = egui::TextStyle::Monospace.resolve(ui.style());
    let fmt = |color| egui::TextFormat::simple(mono.clone(), color);
    let mut job = LayoutJob::default();
    job.append(&format!("dòng {:<9}", h.line), 0.0, fmt(pal.muted));
    job.append(&elide_front(&h.path, MAX_PATH_CHARS), 0.0, fmt(pal.key));
    job.append(&format!("  {}", h.preview), 0.0, fmt(pal.string));
    job.wrap = TextWrapping::truncate_at_width(width - 12.0);
    job
}

/// Giữ `max` ký tự cuối, thêm `…` ở đầu nếu bị cắt.
fn elide_front(s: &str, max: usize) -> String {
    let n = s.chars().count();
    if n <= max {
        return s.to_string();
    }
    let tail: String = s.chars().skip(n - (max - 1)).collect();
    format!("…{tail}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elide_front_keeps_tail() {
        assert_eq!(elide_front("$.a.b", 10), "$.a.b");
        assert_eq!(elide_front("$.abcdef", 4), "…def");
    }
}
