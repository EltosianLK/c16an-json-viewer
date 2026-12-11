//! Công cụ trên file đang mở: kiểm tra cấu trúc JSON, xuất bản thu gọn / định dạng đẹp,
//! nén thành `.zip`.
//!
//! Chạy ở luồng nền ([`Job`]); lỗi được định vị (dòng, cột, đoạn trích) ngay ở luồng nền
//! và hiện trong cửa sổ "Lỗi cấu trúc JSON", cây tự nhảy tới nút chứa lỗi.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui::{self, Frame, Key, RichText, Window};
use jv_core::archive::{self, ZipSummary};
use jv_core::format::{self, Style, Summary};
use jv_core::location::Diagnostic;
use jv_core::preview::{group_digits, human_size};
use jv_core::table::{self, Table};
use jv_core::JvError;

use crate::app::{file_name, JvApp};
use crate::job::Job;
use crate::theme::Palette;
use jv_core::i18n::t;
#[allow(unused_imports)]
use jv_core::tr;

/// Kết quả job công cụ.
pub enum Outcome {
    /// JSON hợp lệ (và đã ghi file nếu là xuất).
    Valid(Summary),
    /// JSON sai, đã định vị lỗi.
    Invalid(Diagnostic),
    /// Đã nén thành file `.zip`.
    Zipped(ZipSummary),
    /// Đã lưu dữ liệu đã sửa.
    Saved,
    /// Đã xuất bảng ra CSV: số dòng, cột và lưu ý.
    Csv {
        /// Số dòng dữ liệu.
        rows: u64,
        /// Số cột.
        columns: usize,
        /// Lưu ý (thiếu cột, vượt giới hạn Excel).
        warnings: Vec<String>,
    },
}

/// Việc công cụ cần làm.
#[derive(Debug, Clone)]
pub enum Task {
    /// Kiểm tra cấu trúc.
    Check,
    /// Xuất ra file theo kiểu định dạng.
    Export(PathBuf, Style),
    /// Nén file đang mở thành `.zip`.
    Zip(PathBuf),
    /// Lưu dữ liệu đã sửa ra file.
    Save(PathBuf),
    /// Xuất bảng ra file CSV.
    Csv(PathBuf, Arc<Table>),
}

impl Task {
    fn out(&self) -> Option<PathBuf> {
        match self {
            Task::Check => None,
            Task::Export(path, _) | Task::Zip(path) | Task::Save(path) | Task::Csv(path, _) => {
                Some(path.clone())
            }
        }
    }

    fn label(&self) -> String {
        match self {
            Task::Check => t("Đang kiểm tra cấu trúc JSON").to_string(),
            Task::Export(path, _) => tr!("Đang xuất {0}", file_name(path)),
            Task::Zip(path) => tr!("Đang nén thành {0}", file_name(path)),
            Task::Save(path) => tr!("Đang lưu {0}", file_name(path)),
            Task::Csv(path, _) => tr!("Đang xuất {0}", file_name(path)),
        }
    }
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
    /// Chạy `task` trên file đang mở ở luồng nền.
    pub fn start_tool(&mut self, task: Task, notify: impl Fn() + Send + 'static) {
        let Some(doc) = &self.doc else { return };
        let nav = doc.tree().shared_navigator();
        let input = doc.path().to_path_buf();
        let bom = doc.edit_state().bom;
        let out = task.out();
        let total = match &task {
            Task::Csv(_, table) => table.byte_len(),
            _ => doc.len(),
        };
        let job = Job::spawn(task.label(), total, notify, move |progress, cancel| {
            let bytes = nav.bytes();
            let result = match &task {
                Task::Check => format::validate(bytes, progress, cancel),
                Task::Export(path, style) => {
                    format::format_to_file(bytes, *style, path, progress, cancel)
                }
                Task::Zip(path) => {
                    // Nén nguyên file gốc (kể cả BOM), không cần JSON hợp lệ.
                    return archive::zip_file(&input, path, progress, cancel).map(Outcome::Zipped);
                }
                Task::Save(path) => {
                    return jv_core::edit::save(bytes, bom, path).map(|()| Outcome::Saved);
                }
                Task::Csv(path, table) => {
                    let rows = table::csv_to_file(&nav, table, path, progress, cancel)?;
                    return Ok(Outcome::Csv {
                        rows,
                        columns: table.columns().len(),
                        warnings: table::warnings(table),
                    });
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
        self.tool = Some(ToolJob { job, out });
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
        if let Err(e) = jv_core::output::ensure_distinct(&input, &out) {
            self.set_status(&tr!("Lỗi: {0}", e), true);
            return;
        }
        let ctx = ctx.clone();
        self.start_tool(Task::Export(out, style), move || ctx.request_repaint());
    }

    /// Nén file đang mở thành `<tên>.zip` cạnh file gốc; hỏi trước khi ghi đè.
    pub fn zip_current(&mut self, ctx: &egui::Context) {
        let Some(doc) = &self.doc else { return };
        if doc.is_dirty() {
            self.set_status(t("Hãy lưu thay đổi (Ctrl+S) trước khi nén."), true);
            return;
        }
        let out = archive::zip_path(doc.path());
        if out.exists() && !confirm_overwrite(&out) {
            return;
        }
        let ctx = ctx.clone();
        self.start_tool(Task::Zip(out), move || ctx.request_repaint());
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
                    None => tr!(
                        "✓ JSON hợp lệ · {0} giá trị · sâu tối đa {1} · kiểm tra trong {2} s",
                        group_digits(s.values),
                        s.max_depth,
                        format!("{secs:.2}")
                    ),
                    Some(path) => tr!(
                        "Đã xuất {0} ({1}) trong {2} s",
                        path.display(),
                        human_size(std::fs::metadata(&path).map_or(0, |m| m.len())),
                        format!("{secs:.2}")
                    ),
                };
                self.set_status(&msg, false);
            }
            Ok(Outcome::Zipped(s)) => {
                let ratio = s.archive as f64 * 100.0 / s.uncompressed.max(1) as f64;
                let name = out.as_deref().map_or_else(String::new, file_name);
                let msg = tr!(
                    "Đã nén thành {0}: {1} → {2} ({3}%) trong {4} s",
                    name,
                    human_size(s.uncompressed),
                    human_size(s.archive),
                    format!("{ratio:.1}"),
                    format!("{secs:.2}")
                );
                self.set_status(&msg, false);
            }
            Ok(Outcome::Saved) => {
                if let Some(path) = out {
                    self.on_saved(path, secs);
                }
            }
            Ok(Outcome::Csv {
                rows,
                columns,
                warnings,
            }) => {
                let name = out.as_deref().map_or_else(String::new, file_name);
                let mut msg = tr!(
                    "Đã xuất {0}: {1} dòng × {2} cột trong {3} s.",
                    name,
                    group_digits(rows),
                    columns,
                    format!("{secs:.2}")
                );
                for w in warnings {
                    msg.push(' ');
                    msg.push_str(&w);
                }
                self.set_status(&msg, false);
            }
            Ok(Outcome::Invalid(diag)) => self.show_error(diag, true),
            Err(JvError::Cancelled) => self.set_status(t("Đã huỷ."), false),
            Err(e) => self.set_status(&tr!("Lỗi: {0}", e), true),
        }
    }

    /// Hiện cửa sổ lỗi; nếu lỗi thuộc file đang mở thì nhảy tới nút chứa lỗi.
    pub fn show_error(&mut self, diag: Diagnostic, in_doc: bool) {
        let file = match (&self.doc, in_doc) {
            (Some(doc), true) => file_name(doc.path()),
            _ => self.last_opened.clone(),
        };
        self.set_status(
            &tr!(
                "JSON không hợp lệ tại {0} — xem cửa sổ lỗi.",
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
        Window::new(tr!("Lỗi cấu trúc JSON — {0}", report.file))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                let d = &report.diag;
                ui.label(RichText::new(&d.message).strong().color(pal.error));
                ui.label(RichText::new(tr!("Tại {0}", d.position())).color(pal.muted));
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
                    goto = report.in_doc && ui.button(t("Đến vị trí lỗi")).clicked();
                    if ui.button(t("Copy thông báo")).clicked() {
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

/// Hộp thoại hỏi có ghi đè file `.zip` đã có không.
fn confirm_overwrite(out: &Path) -> bool {
    let answer = rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Warning)
        .set_title(t("File .zip đã tồn tại"))
        .set_description(tr!("{0} đã có. Ghi đè?", out.display()))
        .set_buttons(rfd::MessageButtons::YesNo)
        .show();
    answer == rfd::MessageDialogResult::Yes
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
