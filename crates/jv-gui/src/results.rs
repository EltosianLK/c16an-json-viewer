//! "Tìm tất cả": tìm ở luồng nền, kết quả đổ dần vào bảng dưới cây; nhấp một dòng
//! (hoặc F3 / Shift+F3) để nhảy tới nút đó.

use std::ops::Range;
use std::sync::{Arc, Mutex, PoisonError};

use eframe::egui::text::{LayoutJob, TextWrapping};
use eframe::egui::{self, Align, Button, Layout, RichText, ScrollArea, Sense, Ui};
use jv_core::preview::group_digits;
use jv_core::search::{FindAll, Hit, Query, FIND_ALL_LIMIT};

use crate::app::{mode_note, JvApp};
use crate::job::Job;
use crate::theme::Palette;
use crate::view::{kind_color, paint_row_background};
use jv_core::i18n::t;
#[allow(unused_imports)]
use jv_core::tr;

/// Báo GUI vẽ lại sau mỗi chừng này kết quả (không vẽ lại cho từng kết quả).
const NOTIFY_EVERY: usize = 256;
/// Đường dẫn dài hơn chừng này ký tự chỉ hiện phần đuôi (cây lồng 100.000 cấp).
const MAX_PATH_CHARS: usize = 160;

/// Tình trạng lần tìm.
enum State {
    /// Đang chạy.
    Running(Job<FindAll>),
    /// Đã quét hết; `truncated`: dừng ở giới hạn, còn kết quả chưa liệt kê.
    Done { truncated: bool },
    /// Người dùng dừng giữa chừng, hoặc lỗi.
    Stopped,
}

/// Danh sách kết quả "Tìm tất cả" của một câu tìm.
pub struct Results {
    /// Câu tìm đã chạy.
    pub query: String,
    /// Câu tìm đã phân tích (kèm tuỳ chọn) lúc chạy.
    pub parsed: Query,
    /// Ghi chú chế độ (khớp chính xác, phân biệt hoa thường) cho tiêu đề.
    note: String,
    /// Kết quả đã nhận, theo thứ tự trong file.
    pub hits: Vec<Hit>,
    /// Dòng đang chọn trong bảng.
    pub current: Option<usize>,
    state: State,
    /// Cuộn bảng tới `current` ở frame kế tiếp nếu nó đang khuất.
    reveal: bool,
    /// Các dòng thấy được ở frame trước.
    visible: Range<usize>,
    /// Luồng nền đẩy kết quả vào đây, luồng UI rút ra mỗi frame.
    inbox: Arc<Mutex<Vec<Hit>>>,
}

impl Results {
    /// Job đang chạy, nếu có.
    pub fn job(&self) -> Option<&Job<FindAll>> {
        match &self.state {
            State::Running(job) => Some(job),
            _ => None,
        }
    }

    /// Rút các kết quả mới từ luồng nền.
    fn drain(&mut self) {
        let mut inbox = self.inbox.lock().unwrap_or_else(PoisonError::into_inner);
        self.hits.append(&mut inbox);
    }

    /// Dòng tiêu đề bảng, ví dụ `1.234 kết quả cho “KH01”`.
    pub fn header(&self) -> String {
        let n = group_digits(self.hits.len() as u64);
        let q = format!("“{}”{}", self.query, self.note);
        match self.state {
            State::Running(_) => tr!("Đang tìm… {0} kết quả cho {1}", n, q),
            State::Done { truncated: true } => {
                tr!(
                    "{0} kết quả đầu tiên cho {1} — còn nữa, hãy thu hẹp câu tìm",
                    n,
                    q
                )
            }
            State::Done { truncated: false } => tr!("{0} kết quả cho {1}", n, q),
            State::Stopped => tr!("{0} kết quả cho {1} — đã dừng", n, q),
        }
    }

    /// Danh sách dạng TSV (có dòng tiêu đề) để dán vào Excel.
    pub fn to_tsv(&self) -> String {
        let mut out = String::from("dong\tduong_dan\txem_truoc\n");
        for h in &self.hits {
            out.push_str(&h.tsv_row());
            out.push('\n');
        }
        out
    }

    /// Dừng job (nếu đang chạy), giữ các kết quả đã có. Trả `true` nếu đã dừng một job.
    pub fn stop(&mut self) -> bool {
        self.drain();
        let running = matches!(self.state, State::Running(_));
        if running {
            self.state = State::Stopped; // drop job = huỷ
        }
        running
    }
}

impl JvApp {
    /// Chạy "Tìm tất cả" cho câu trong ô tìm kiếm (thay danh sách cũ).
    pub fn start_find_all(&mut self, notify: impl Fn() + Clone + Send + 'static) {
        let Some(doc) = &self.doc else { return };
        let query = self.search.query.clone();
        if query.is_empty() {
            return;
        }
        let nav = doc.tree().shared_navigator();
        let parsed = self.search.parse(&query);
        let note = mode_note(&parsed);
        let parsed_copy = parsed.clone();
        let inbox = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&inbox);
        let wake = notify.clone();
        let label = tr!("Đang tìm tất cả “{0}”", query);
        let job = Job::spawn(label, doc.len(), notify, move |progress, cancel| {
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
        });
        self.search.results = Some(Results {
            query,
            parsed: parsed_copy,
            note,
            hits: Vec::new(),
            current: None,
            state: State::Running(job),
            reveal: false,
            visible: 0..0,
            inbox,
        });
    }

    /// Nhận kết quả mới / kết thúc job "Tìm tất cả" (gọi mỗi frame).
    pub fn poll_find_all(&mut self) {
        let Some(r) = self.search.results.as_mut() else {
            return;
        };
        let finished = match &mut r.state {
            State::Running(job) => job.poll(),
            _ => None,
        };
        r.drain();
        let Some(result) = finished else { return };
        let (msg, error) = match result {
            Ok(summary) => {
                r.state = State::Done {
                    truncated: summary.truncated,
                };
                (r.header(), r.hits.is_empty())
            }
            Err(e) => {
                r.state = State::Stopped;
                (tr!("Lỗi: {0}", e), true)
            }
        };
        self.set_status(&msg, error);
    }

    /// F3 / Shift+F3 đi theo bảng khi bảng đang mở cho đúng câu trong ô tìm kiếm.
    pub fn results_active(&self) -> bool {
        let s = &self.search;
        s.results
            .as_ref()
            .is_some_and(|r| !r.hits.is_empty() && r.parsed == s.parse(&s.query))
    }

    /// Nhảy tới kết quả kế tiếp (`forward`) hoặc trước đó, quay vòng.
    pub fn step_result(&mut self, forward: bool) {
        let Some(r) = self.search.results.as_ref().filter(|r| !r.hits.is_empty()) else {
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
        let (Some(r), Some(doc)) = (self.search.results.as_mut(), self.doc.as_mut()) else {
            return;
        };
        let Some(hit) = r.hits.get(i) else { return };
        let (msg, error) = match doc.reveal(hit.offset) {
            Ok(_) => {
                let n = r.hits.len();
                let path = doc.selected_path();
                let msg = tr!("Kết quả {0}/{1} · dòng {2} · {3}", i + 1, n, hit.line, path);
                (msg, false)
            }
            Err(e) => (tr!("Lỗi: {0}", e), true),
        };
        r.current = Some(i);
        r.reveal = true;
        self.set_status(&msg, error);
    }

    /// Bảng kết quả dưới cây.
    pub fn results_panel(&mut self, ui: &mut Ui, pal: &Palette) {
        let Some(r) = self.search.results.as_mut() else {
            return;
        };
        let mut close = false;
        ui.horizontal(|ui| {
            ui.label(RichText::new(r.header()).strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                close = ui.button(t("Đóng")).clicked();
                let copy = ui.add_enabled(!r.hits.is_empty(), Button::new(t("Copy danh sách")));
                if copy
                    .on_hover_text(t("Copy dạng TSV, dán thẳng vào Excel"))
                    .clicked()
                {
                    ui.ctx().copy_text(r.to_tsv());
                }
            });
        });
        ui.separator();
        let picked = hit_list(ui, r, pal);
        if close {
            self.search.results = None;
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
    let target = r.current.filter(|_| std::mem::take(&mut r.reveal));
    if let Some(i) = target.filter(|i| !r.visible.contains(i)) {
        let visible = (ui.available_height() / row_height).max(1.0);
        let top = (i as f32 - visible / 2.0).max(0.0);
        area = area.vertical_scroll_offset(top * row_height);
    }
    let mono = egui::TextStyle::Monospace.resolve(ui.style());
    let mut picked = None;
    area.show_rows(ui, row_height, r.hits.len(), |ui, range| {
        r.visible = range.clone();
        for i in range {
            let size = egui::vec2(ui.available_width(), row_height);
            let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
            paint_row_background(ui, rect, r.current == Some(i), resp.hovered(), pal);
            let line = hit_line(&r.hits[i], &mono, pal, rect.width());
            let galley = ui.painter().layout_job(line);
            let pos = rect.left_center() + egui::vec2(8.0, -galley.size().y / 2.0);
            ui.painter().galley(pos, galley, pal.muted);
            if resp.clicked() {
                picked = Some(i);
            }
        }
    });
    picked
}

/// Một dòng kết quả: `dòng N   $.đường.dẫn   xem trước`, cắt bớt cho vừa `width`.
fn hit_line(h: &Hit, mono: &egui::FontId, pal: &Palette, width: f32) -> LayoutJob {
    let fmt = |color| egui::TextFormat::simple(mono.clone(), color);
    let mut job = LayoutJob::default();
    job.append(
        &tr!("dòng {0}", format!("{:<9}", h.line)),
        0.0,
        fmt(pal.muted),
    );
    job.append(&elide_front(&h.path, MAX_PATH_CHARS), 0.0, fmt(pal.key));
    job.append(
        &format!("  {}", h.preview),
        0.0,
        fmt(kind_color(pal, h.kind)),
    );
    job.wrap = TextWrapping::truncate_at_width(width - 16.0);
    job
}

/// Giữ khoảng `max` ký tự cuối (`…` ở đầu nếu bị cắt); chỉ duyệt phần đuôi.
fn elide_front(s: &str, max: usize) -> std::borrow::Cow<'_, str> {
    let mut tail = s.char_indices().rev().map(|(i, _)| i);
    // Còn ký tự thứ `max + 1` (tính từ cuối) mới phải cắt; giữ `max - 1` ký tự + `…`.
    let cut = tail.nth(max.saturating_sub(2));
    match (cut, tail.nth(1)) {
        (Some(cut), Some(_)) => format!("…{}", &s[cut..]).into(),
        _ => s.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elide_front_keeps_tail() {
        assert_eq!(elide_front("$.a.b", 10), "$.a.b");
        assert_eq!(elide_front("$.abcd", 6), "$.abcd");
        assert_eq!(elide_front("$.abcdef", 4), "…def");
        assert_eq!(elide_front("ầầầầ", 3), "…ầầ");
    }
}
