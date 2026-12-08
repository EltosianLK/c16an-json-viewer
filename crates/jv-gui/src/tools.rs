//! Công cụ trên file đang mở: kiểm tra cấu trúc JSON, xuất bản thu gọn / định dạng đẹp.
//!
//! Chạy ở luồng nền ([`Job`]); lỗi được định vị (dòng, cột, đoạn trích) ngay ở luồng nền
//! và hiện trong cửa sổ "Lỗi cấu trúc JSON", cây tự nhảy tới nút chứa lỗi.

use std::path::{Path, PathBuf};

use eframe::egui::{self, Frame, Key, RichText, Window};
use jv_core::format::{self, Style, Summary};
use jv_core::location::Diagnostic;
use jv_core::preview::{group_digits, human_size};
use jv_core::JvError;

use crate::app::{file_name, JvApp};
use crate::job::Job;
use crate::theme::Palette;

/// Kết quả job công cụ.
pub enum Outcome {
    /// JSON hợp lệ (và đã ghi file nếu là xuất).
    Valid(Summary),
    /// JSON sai, đã định vị lỗi.
    Invalid(Diagnostic),
}

/// Job công cụ đang chạy; `out` là file đích nếu là xuất.
pub struct ToolJob {
    /// Job nền.
    pub job: Job<Outcome>,
    /// File đích (xuất) hoặc `None` (chỉ kiểm tra).
    pub out: Option<PathBuf>,
}

/// Lỗi cấu trúc đang hiển thị.
#[derive(Debug, Clone)]
pub struct ErrorReport {
    /// Vị trí và thông báo lỗi.
    pub diag: Diagnostic,
    /// Tên file bị lỗi.
    pub file: String,
    /// Lỗi thuộc file đang mở (cho phép "Đến vị trí lỗi").
    pub in_doc: bool,
}

impl JvApp {
    /// Chạy kiểm tra (`out = None`) hoặc xuất ra `out` theo kiểu đã chọn, ở luồng nền.
    pub fn start_tool(
        &mut self,
        out: Option<(PathBuf, Style)>,
        notify: impl Fn() + Send + 'static,
    ) {
        let Some(doc) = &self.doc else { return };
        let nav = doc.tree().shared_navigator();
        let label = match &out {
            None => "Đang kiểm tra cấu trúc JSON".to_string(),
            Some((path, _)) => format!("Đang xuất {}", file_name(path)),
        };
        let target = out.clone();
        let job = Job::spawn(label, doc.len(), notify, move |progress, cancel| {
            let bytes = nav.bytes();
            let result = match &target {
                None => format::validate(bytes, progress, cancel),
                Some((path, style)) => {
                    format::format_to_file(bytes, *style, path, progress, cancel)
                }
            };
            match result {
                Ok(summary) => Ok(Outcome::Valid(summary)),
                Err(e) => {
                    let diag = Diagnostic::new(&e, bytes).ok_or(e)?;
                    // Nạp sẵn đường tới nút lỗi để nhảy tới trên luồng UI không bị khựng;
                    // thất bại thì bỏ qua, UI sẽ tự nạp khi nhảy tới.
                    let _ = nav.warm_path(diag.offset);
                    Ok(Outcome::Invalid(diag))
                }
            }
        });
        self.tool = Some(ToolJob {
            job,
            out: out.map(|(path, _)| path),
        });
    }

    /// Hộp thoại chọn nơi lưu rồi xuất file đang mở theo `style`.
    pub fn export_dialog(&mut self, style: Style, ctx: &egui::Context) {
        let Some(doc) = &self.doc else { return };
        let input = doc.path().to_path_buf();
        let mut dialog = rfd::FileDialog::new()
            .add_filter("JSON", &["json"])
            .set_file_name(suggested_name(&input, style));
        if let Some(dir) = input.parent() {
            dialog = dialog.set_directory(dir);
        }
        let Some(out) = dialog.save_file() else {
            return;
        };
        if let Err(e) = format::ensure_distinct(&input, &out) {
            self.set_status(&format!("Lỗi: {e}"), true);
            return;
        }
        let ctx = ctx.clone();
        self.start_tool(Some((out, style)), move || ctx.request_repaint());
    }

    /// Nhận kết quả job công cụ (gọi từ `poll_jobs`).
    pub fn on_tool_done(
        &mut self,
        result: Result<Outcome, JvError>,
        out: Option<PathBuf>,
        secs: f64,
    ) {
        match result {
            Ok(Outcome::Valid(s)) => {
                let msg = match out {
                    None => format!(
                        "✓ JSON hợp lệ · {} giá trị · sâu tối đa {} · kiểm tra trong {secs:.2} s",
                        group_digits(s.values),
                        s.max_depth
                    ),
                    Some(path) => format!(
                        "Đã xuất {} ({}) trong {secs:.2} s",
                        path.display(),
                        human_size(std::fs::metadata(&path).map_or(0, |m| m.len()))
                    ),
                };
                self.set_status(&msg, false);
            }
            Ok(Outcome::Invalid(diag)) => self.show_error(diag, true),
            Err(JvError::Cancelled) => self.set_status("Đã huỷ.", false),
            Err(e) => self.set_status(&format!("Lỗi: {e}"), true),
        }
    }

    /// Hiện cửa sổ lỗi; nếu lỗi thuộc file đang mở thì nhảy tới nút chứa lỗi.
    pub fn show_error(&mut self, diag: Diagnostic, in_doc: bool) {
        let file = match (&self.doc, in_doc) {
            (Some(doc), true) => file_name(doc.path()),
            _ => self.last_opened.clone(),
        };
        self.set_status(
            &format!(
                "JSON không hợp lệ tại {} — xem cửa sổ lỗi.",
                diag.position()
            ),
            true,
        );
        self.report = Some(ErrorReport { diag, file, in_doc });
        if in_doc {
            self.goto_error();
        }
    }

    /// Chọn và cuộn tới nút chứa vị trí lỗi.
    fn goto_error(&mut self) {
        let (Some(doc), Some(report)) = (self.doc.as_mut(), &self.report) else {
            return;
        };
        // Lỗi nằm ngoài giá trị gốc (dữ liệu thừa ở cuối) thì không có nút để nhảy tới.
        let _ = doc.reveal(report.diag.offset);
    }

    /// Cửa sổ "Lỗi cấu trúc JSON": thông báo, dòng/cột, đoạn trích có `^` chỉ chỗ sai.
    pub fn error_window(&mut self, ctx: &egui::Context, pal: &Palette) {
        let Some(report) = self.report.clone() else {
            return;
        };
        let mut open = !ctx.input(|i| i.key_pressed(Key::Escape));
        let mut goto = false;
        Window::new(format!("Lỗi cấu trúc JSON — {}", report.file))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                let d = &report.diag;
                ui.label(RichText::new(&d.message).strong().color(pal.error));
                ui.label(RichText::new(format!("Tại {}", d.position())).color(pal.muted));
                ui.add_space(6.0);
                Frame::new()
                    .fill(ui.visuals().extreme_bg_color)
                    .inner_margin(8.0)
                    .corner_radius(4.0)
                    .show(ui, |ui| {
                        ui.label(RichText::new(&d.excerpt).monospace());
                        ui.label(
                            RichText::new(d.caret_line())
                                .monospace()
                                .strong()
                                .color(pal.error),
                        );
                    });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    goto = report.in_doc && ui.button("Đến vị trí lỗi").clicked();
                    if ui.button("Copy thông báo").clicked() {
                        ui.ctx()
                            .copy_text(format!("{}\n{}", d.message, d.position()));
                    }
                });
            });
        if goto {
            self.goto_error();
        }
        if !open {
            self.report = None;
        }
    }
}

/// Tên gợi ý khi lưu: `du-lieu.min.json` / `du-lieu.pretty.json`.
fn suggested_name(input: &Path, style: Style) -> String {
    let stem = input
        .file_stem()
        .map_or_else(|| "output".into(), |s| s.to_string_lossy().into_owned());
    match style {
        Style::Compact => format!("{stem}.min.json"),
        Style::Pretty(_) => format!("{stem}.pretty.json"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jv_core::format::Indent;

    #[test]
    fn suggested_names() {
        let p = Path::new("/d/du lieu.json");
        assert_eq!(suggested_name(p, Style::Compact), "du lieu.min.json");
        assert_eq!(
            suggested_name(p, Style::Pretty(Indent::Tab)),
            "du lieu.pretty.json"
        );
    }
}
