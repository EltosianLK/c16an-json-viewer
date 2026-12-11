//! Sửa file đang mở: sửa giá trị, đổi tên khoá, thêm, xoá, hoàn tác / làm lại, lưu.
//!
//! Mỗi thao tác tạo một bản vá ([`jv_core::edit::Patch`]); áp bản vá và dựng lại chỉ mục chạy
//! ở luồng nền ([`EditJob`]), xong thì thay document mới, giữ nguyên các nút đang bung và chọn
//! đúng chỗ vừa sửa. File gốc không bị động tới cho đến khi người dùng lưu.

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{
    self, Button, Key, Modifiers, RichText, ScrollArea, TextEdit, ViewportCommand, Window,
};
use jv_core::edit::{self, check_value, quote, Patch};
use jv_core::location::Diagnostic;
use jv_core::path::decode_string;
use jv_core::preview::human_size;
use jv_core::{ChildEntry, Container, ContainerKind, JvError, Span, StructuralIndex, ValueKind};

use crate::app::{file_name, JvApp};
use crate::document::{Document, ViewState};
use crate::job::Job;
use crate::theme::Palette;
use crate::tools::Task;
use jv_core::i18n::t;
#[allow(unused_imports)]
use jv_core::tr;

/// Giá trị lớn hơn ngưỡng này không sửa trong hộp thoại (ô nhập văn bản lớn rất chậm).
pub const MAX_EDIT_BYTES: usize = 1 << 20;

/// Loại thao tác sửa cần hộp thoại.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditKind {
    /// Sửa giá trị của nút đang chọn.
    Value,
    /// Đổi tên khoá của nút đang chọn.
    Key,
    /// Thêm phần tử ngay sau nút đang chọn.
    InsertAfter,
    /// Thêm phần tử vào cuối container đang chọn.
    Append,
}

/// Hộp thoại sửa đang mở.
pub struct Editor {
    kind: EditKind,
    /// Nút đang chọn lúc mở hộp thoại.
    entry: ChildEntry,
    /// Container đích (thao tác thêm vào cuối).
    container: Option<Container>,
    path: String,
    needs_key: bool,
    /// Tên khoá đang nhập.
    pub key: String,
    /// Giá trị đang nhập.
    pub value: String,
    /// Nhập văn bản thường (tự thêm ngoặc kép, escape) thay vì JSON.
    pub as_text: bool,
    focus: bool,
}

impl Editor {
    fn title(&self) -> &'static str {
        match self.kind {
            EditKind::Value => t("Sửa giá trị"),
            EditKind::Key => t("Đổi tên khoá"),
            EditKind::InsertAfter => t("Thêm phần tử phía sau"),
            EditKind::Append => t("Thêm phần tử vào cuối"),
        }
    }

    /// Giá trị JSON sẽ ghi (`as_text` → chuỗi JSON) hoặc lỗi kèm dòng/cột.
    pub fn json_value(&self) -> Result<String, String> {
        let text = if self.as_text {
            quote(&self.value)
        } else {
            self.value.clone()
        };
        match check_value(&text) {
            Ok(v) => Ok(v.to_string()),
            Err(e) => Err(match Diagnostic::new(&e, text.as_bytes()) {
                Some(d) => tr!(
                    "{0} (dòng {1}, cột {2})",
                    d.message,
                    d.location.line,
                    d.location.column
                ),
                None => e.to_string(),
            }),
        }
    }

    /// Đầu vào đủ để áp dụng: `Ok(())` hoặc lý do.
    fn check(&self) -> Result<(), String> {
        if self.needs_key && self.key.is_empty() {
            return Err(t("Nhập tên khoá.").into());
        }
        if self.kind == EditKind::Key {
            return Ok(());
        }
        if self.value.trim().is_empty() && !self.as_text {
            return Err(t("Nhập giá trị JSON, ví dụ 123, \"chuỗi\", true, null, [], {}.").into());
        }
        self.json_value().map(|_| ())
    }

    /// Đổi chế độ nhập: văn bản ↔ JSON, chuyển nội dung tương ứng.
    fn switch_mode(&mut self) {
        if self.as_text {
            let v = self.value.trim();
            if v.starts_with('"') && check_value(v).is_ok() {
                self.value = decode_string(v.as_bytes(), span_of(v));
            }
        } else {
            self.value = quote(&self.value);
        }
    }

    /// Tạo bản vá trên dữ liệu hiện tại.
    fn patch(&self, doc: &Document) -> jv_core::Result<Patch> {
        let nav = doc.tree().navigator();
        let bytes = nav.bytes();
        let key = self.needs_key.then_some(self.key.as_str());
        let value = || {
            self.json_value()
                .map_err(|_| refused(t("giá trị không hợp lệ")))
        };
        match self.kind {
            EditKind::Value => edit::set_value(bytes, &self.entry, &value()?),
            EditKind::Key => edit::rename_key(bytes, &self.entry, &self.key),
            EditKind::InsertAfter => edit::insert_after(bytes, &self.entry, key, &value()?),
            EditKind::Append => {
                let c = self
                    .container
                    .ok_or_else(|| refused(t("không phải container")))?;
                match c.child_count.checked_sub(1) {
                    None => edit::insert_into_empty(bytes, c.span(), key, &value()?),
                    Some(last) => {
                        let last = nav
                            .nth_child(&c, last)?
                            .ok_or_else(|| refused(t("không tìm thấy phần tử cuối")))?;
                        edit::insert_after(bytes, &last, key, &value()?)
                    }
                }
            }
        }
    }

    fn done_message(&self) -> String {
        match self.kind {
            EditKind::Value => tr!("Đã sửa giá trị {0}", self.path),
            EditKind::Key => tr!("Đã đổi tên khoá {0} thành “{1}”", self.path, self.key),
            EditKind::InsertAfter => tr!("Đã thêm phần tử sau {0}", self.path),
            EditKind::Append => tr!("Đã thêm phần tử vào cuối {0}", self.path),
        }
    }
}

fn span_of(s: &str) -> Span {
    Span {
        start: 0,
        end: s.len() as u64,
    }
}

fn refused(reason: &'static str) -> JvError {
    JvError::EditRefused { reason }
}

/// Thao tác mà job sửa đang thực hiện (để cập nhật lịch sử khi xong).
enum Action {
    /// Áp bản vá mới, kèm thông báo khi xong.
    Apply(Patch, String),
    Undo,
    Redo,
}

/// Dữ liệu mới sau khi áp bản vá.
pub struct Rebuilt {
    bytes: Arc<Vec<u8>>,
    index: StructuralIndex,
}

/// Job áp bản vá + dựng lại chỉ mục.
pub struct EditJob {
    /// Job nền.
    pub job: Job<Rebuilt>,
    action: Action,
    focus: u64,
    view: ViewState,
}

impl JvApp {
    /// Có thể sửa: đã mở file, không có job hay hộp thoại sửa nào đang chạy.
    pub fn can_edit(&self) -> bool {
        self.doc.is_some()
            && self.loading.is_none()
            && self.tool.is_none()
            && self.edit_job.is_none()
            && self.editor.is_none()
    }

    /// Thao tác `kind` dùng được với nút đang chọn không.
    pub fn can_open_editor(&self, kind: EditKind) -> bool {
        let Some(doc) = self.doc.as_ref().filter(|_| self.can_edit()) else {
            return false;
        };
        let Some(entry) = doc.selected_entry() else {
            return false;
        };
        match kind {
            EditKind::Value => (entry.value.len() as usize) <= MAX_EDIT_BYTES,
            EditKind::Key => entry.key.is_some(),
            EditKind::InsertAfter => !doc.selected_is_root(),
            EditKind::Append => entry.is_container(),
        }
    }

    /// Có thể xoá nút đang chọn.
    pub fn can_delete(&self) -> bool {
        self.doc.as_ref().is_some_and(|d| {
            self.can_edit() && d.selected_entry().is_some() && !d.selected_is_root()
        })
    }

    /// Mở hộp thoại sửa cho nút đang chọn.
    pub fn open_editor(&mut self, kind: EditKind) {
        if !self.can_open_editor(kind) {
            if kind == EditKind::Value {
                let msg = tr!(
                    "Giá trị lớn hơn {0} không sửa trực tiếp được.",
                    human_size(MAX_EDIT_BYTES as u64)
                );
                self.set_status(&msg, true);
            }
            return;
        }
        let Some(doc) = &self.doc else { return };
        let Some(entry) = doc.selected_entry() else {
            return;
        };
        let nav = doc.tree().navigator();
        let container = nav.container_of(&entry).copied();
        let needs_key = match kind {
            EditKind::Value | EditKind::Key => kind == EditKind::Key,
            EditKind::InsertAfter => entry.key.is_some(),
            EditKind::Append => container.is_some_and(|c| c.kind == ContainerKind::Object),
        };
        let bytes = nav.bytes();
        let is_string = entry.kind == ValueKind::String;
        let (key, value) = match kind {
            EditKind::Value if is_string => (String::new(), decode_string(bytes, entry.value)),
            EditKind::Value => {
                let raw = &bytes[entry.value.start as usize..entry.value.end as usize];
                (String::new(), String::from_utf8_lossy(raw).into_owned())
            }
            EditKind::Key => (
                entry
                    .key
                    .map(|k| decode_string(bytes, k))
                    .unwrap_or_default(),
                String::new(),
            ),
            EditKind::InsertAfter | EditKind::Append => (String::new(), String::new()),
        };
        self.editor = Some(Editor {
            kind,
            entry,
            container,
            path: doc.selected_path(),
            needs_key,
            key,
            value,
            as_text: kind == EditKind::Value && is_string,
            focus: true,
        });
    }

    /// Áp dụng hộp thoại sửa: tạo bản vá và dựng lại ở luồng nền.
    pub fn apply_editor(&mut self, notify: impl Fn() + Send + 'static) {
        let (Some(ed), Some(doc)) = (self.editor.as_ref(), self.doc.as_ref()) else {
            return;
        };
        if let Err(msg) = ed.check() {
            self.set_status(&msg, true);
            return;
        }
        match ed.patch(doc) {
            Ok(patch) => {
                let msg = ed.done_message();
                self.editor = None;
                self.start_edit(Action::Apply(patch, msg), notify);
            }
            Err(e) => self.set_status(&tr!("Lỗi: {0}", e), true),
        }
    }

    /// Xoá nút đang chọn.
    pub fn delete_selected(&mut self, notify: impl Fn() + Send + 'static) {
        if !self.can_delete() {
            return;
        }
        let Some(doc) = &self.doc else { return };
        let Some(entry) = doc.selected_entry() else {
            return;
        };
        match edit::delete(doc.tree().navigator().bytes(), &entry) {
            Ok(patch) => {
                let msg = tr!("Đã xoá {0}", doc.selected_path());
                self.start_edit(Action::Apply(patch, msg), notify);
            }
            Err(e) => self.set_status(&tr!("Lỗi: {0}", e), true),
        }
    }

    /// Hoàn tác thao tác sửa gần nhất.
    pub fn undo(&mut self, notify: impl Fn() + Send + 'static) {
        if self.can_edit() && self.history_can(|h| h.can_undo()) {
            self.start_edit(Action::Undo, notify);
        }
    }

    /// Làm lại thao tác vừa hoàn tác.
    pub fn redo(&mut self, notify: impl Fn() + Send + 'static) {
        if self.can_edit() && self.history_can(|h| h.can_redo()) {
            self.start_edit(Action::Redo, notify);
        }
    }

    /// Kiểm tra lịch sử sửa của file đang mở.
    pub fn history_can(&self, f: impl Fn(&edit::History) -> bool) -> bool {
        self.doc
            .as_ref()
            .is_some_and(|d| f(&d.edit_state().history))
    }

    fn start_edit(&mut self, action: Action, notify: impl Fn() + Send + 'static) {
        let Some(doc) = self.doc.as_mut() else { return };
        let history = &doc.edit_state().history;
        let patch = match &action {
            Action::Apply(p, _) => Some(p.clone()),
            Action::Undo => history.undo_patch(),
            Action::Redo => history.redo_patch(),
        };
        let Some(patch) = patch else { return };
        let view = doc.view_state();
        let nav = doc.tree().shared_navigator();
        let cfg = self.cfg.clone();
        let focus = patch.focus_new;
        let job = Job::spawn(
            t("Đang áp dụng thay đổi"),
            doc.len(),
            notify,
            move |progress, cancel| {
                let bytes = patch.apply(nav.bytes())?;
                drop(nav);
                let index = StructuralIndex::build_with_config(&bytes, &cfg, progress, cancel)?;
                Ok(Rebuilt {
                    bytes: Arc::new(bytes),
                    index,
                })
            },
        );
        self.edit_job = Some(EditJob {
            job,
            action,
            focus,
            view,
        });
    }

    /// Nhận kết quả job sửa (gọi từ `poll_jobs`).
    pub fn poll_edit_job(&mut self) {
        let Some(result) = self.edit_job.as_mut().and_then(|j| j.job.poll()) else {
            return;
        };
        let Some(EditJob {
            action,
            focus,
            view,
            ..
        }) = self.edit_job.take()
        else {
            return;
        };
        match result.and_then(|r| self.replace_document(r, action, focus, &view)) {
            Ok(msg) => self.set_status(&tr!("{0} · chưa lưu (Ctrl+S để lưu).", msg), false),
            Err(JvError::Cancelled) => self.set_status(t("Đã huỷ thay đổi."), false),
            Err(e) => self.set_status(&tr!("Không áp dụng được thay đổi: {0}", e), true),
        }
    }

    /// Thay document bằng dữ liệu đã sửa, chuyển lịch sử sang và khôi phục cây.
    fn replace_document(
        &mut self,
        r: Rebuilt,
        action: Action,
        focus: u64,
        view: &ViewState,
    ) -> jv_core::Result<String> {
        let Some(old) = self.doc.as_mut() else {
            return Err(JvError::Cancelled);
        };
        let src: Arc<dyn jv_core::ByteSource> = r.bytes;
        let mut doc = Document::new(old.path().to_path_buf(), src, r.index, self.cfg.clone())?;
        let mut state = std::mem::take(old.edit_state_mut());
        let msg = match action {
            Action::Apply(patch, msg) => {
                state.history.record(patch);
                msg
            }
            Action::Undo => {
                state.history.commit_undo();
                t("Đã hoàn tác").to_string()
            }
            Action::Redo => {
                state.history.commit_redo();
                t("Đã làm lại").to_string()
            }
        };
        state.in_memory = true;
        doc.set_edit_state(state);
        // Không khôi phục được cây (hiếm) thì vẫn giữ dữ liệu đã sửa, chỉ mất trạng thái bung.
        let _ = doc.restore(view, focus);
        self.doc = Some(doc);
        self.forget_offsets();
        Ok(msg)
    }

    /// Lưu đè file đang mở (Ctrl+S).
    pub fn save(&mut self, ctx: &egui::Context) {
        let Some(doc) = self.doc.as_ref().filter(|d| d.is_dirty()) else {
            return;
        };
        let path = doc.path().to_path_buf();
        let ctx = ctx.clone();
        self.start_tool(Task::Save(path), move || ctx.request_repaint());
    }

    /// Lưu dữ liệu đã sửa ra file khác (Ctrl+Shift+S).
    pub fn save_as(&mut self, ctx: &egui::Context) {
        let Some(doc) = self.doc.as_ref().filter(|d| d.edit_state().in_memory) else {
            return;
        };
        let mut dialog = rfd::FileDialog::new()
            .add_filter("JSON", &["json"])
            .set_file_name(file_name(doc.path()));
        if let Some(dir) = doc.path().parent() {
            dialog = dialog.set_directory(dir);
        }
        let Some(path) = dialog.save_file() else {
            return;
        };
        let ctx = ctx.clone();
        self.start_tool(Task::Save(path), move || ctx.request_repaint());
    }

    /// Lưu xong (từ job công cụ): đánh dấu đã lưu, cập nhật đường dẫn nếu "Lưu thành…".
    pub fn on_saved(&mut self, path: PathBuf, secs: f64) {
        let Some(doc) = self.doc.as_mut() else { return };
        doc.edit_state_mut().history.mark_saved();
        let size = std::fs::metadata(&path).map_or(0, |m| m.len());
        let msg = tr!(
            "Đã lưu {0} ({1}) trong {2} s",
            path.display(),
            human_size(size),
            format!("{secs:.2}")
        );
        doc.set_path(path);
        self.set_status(&msg, false);
    }

    /// Có thay đổi chưa lưu thì hỏi Lưu / Không lưu / Huỷ. Trả `true` nếu được phép bỏ
    /// document hiện tại (đã lưu xong hoặc chọn không lưu).
    pub fn confirm_discard(&mut self) -> bool {
        let Some(doc) = self.doc.as_ref().filter(|d| d.is_dirty()) else {
            return true;
        };
        let answer = rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Warning)
            .set_title(t("Thay đổi chưa lưu"))
            .set_description(tr!(
                "Lưu các thay đổi vào {0} trước khi đóng?",
                file_name(doc.path())
            ))
            .set_buttons(rfd::MessageButtons::YesNoCancelCustom(
                t("Lưu").into(),
                t("Không lưu").into(),
                t("Huỷ").into(),
            ))
            .show();
        match answer {
            rfd::MessageDialogResult::Custom(s) if s == t("Lưu") => self.save_now(),
            rfd::MessageDialogResult::Custom(s) if s == t("Không lưu") => true,
            rfd::MessageDialogResult::Yes => self.save_now(),
            rfd::MessageDialogResult::No => true,
            _ => false,
        }
    }

    /// Lưu ngay trên luồng hiện tại (dùng khi sắp đóng / mở file khác).
    fn save_now(&mut self) -> bool {
        let Some(doc) = self.doc.as_mut() else {
            return true;
        };
        let bom = doc.edit_state().bom;
        match edit::save(doc.tree().navigator().bytes(), bom, doc.path()) {
            Ok(()) => {
                doc.edit_state_mut().history.mark_saved();
                true
            }
            Err(e) => {
                self.set_status(&tr!("Lưu thất bại: {0}", e), true);
                false
            }
        }
    }

    /// Chặn đóng cửa sổ khi còn thay đổi chưa lưu (gọi mỗi frame).
    pub fn guard_close(&mut self, ctx: &egui::Context) {
        if !ctx.input(|i| i.viewport().close_requested()) || self.allow_close {
            return;
        }
        if !self.doc.as_ref().is_some_and(Document::is_dirty) {
            return;
        }
        ctx.send_viewport_cmd(ViewportCommand::CancelClose);
        if self.confirm_discard() {
            self.allow_close = true;
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }

    /// Cửa sổ hộp thoại sửa: ô tên khoá / giá trị, kiểm tra hợp lệ ngay khi gõ.
    pub fn editor_window(&mut self, ctx: &egui::Context, pal: &Palette) {
        let Some(ed) = self.editor.as_mut() else {
            return;
        };
        let mut open = !ctx.input(|i| i.key_pressed(Key::Escape));
        // Đọc Ctrl+Enter trước khi ô nhập nhiều dòng biến nó thành xuống dòng.
        let mut apply = ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter));
        let mut cancel = false;
        Window::new(ed.title())
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(560.0)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label(RichText::new(&ed.path).monospace().color(pal.muted));
                ui.add_space(4.0);
                if ed.needs_key {
                    ui.label(t("Tên khoá"));
                    let r = ui.add(
                        TextEdit::singleline(&mut ed.key)
                            .desired_width(f32::INFINITY)
                            .hint_text(t("ví dụ: ma_kh")),
                    );
                    if std::mem::take(&mut ed.focus) {
                        r.request_focus();
                    }
                    apply |= r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                }
                if ed.kind != EditKind::Key {
                    value_field(ui, ed);
                }
                ui.add_space(4.0);
                let check = ed.check();
                match &check {
                    Ok(()) => ui.label(RichText::new(t("✓ Hợp lệ")).color(pal.string)),
                    Err(msg) => ui.label(RichText::new(format!("✗ {msg}")).color(pal.error)),
                };
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    apply |= ui
                        .add_enabled(check.is_ok(), Button::new(t("Áp dụng")))
                        .on_hover_text("Ctrl+Enter")
                        .clicked();
                    cancel = ui.button(t("Huỷ")).on_hover_text("Esc").clicked();
                });
            });
        if !open || cancel {
            self.editor = None;
        } else if apply && ed_valid(self.editor.as_ref()) {
            let ctx = ctx.clone();
            self.apply_editor(move || ctx.request_repaint());
        }
    }
}

fn ed_valid(ed: Option<&Editor>) -> bool {
    ed.is_some_and(|e| e.check().is_ok())
}

/// Ô nhập giá trị (nhiều dòng) + lựa chọn nhập văn bản thường.
fn value_field(ui: &mut egui::Ui, ed: &mut Editor) {
    ui.horizontal(|ui| {
        ui.label(t("Giá trị"));
        let toggled = ui
            .checkbox(&mut ed.as_text, t("Văn bản thường (tự thêm ngoặc kép)"))
            .on_hover_text(t(
                "Bỏ chọn để nhập JSON: số, true/false, null, mảng, object…",
            ))
            .changed();
        if toggled {
            ed.switch_mode();
        }
    });
    let hint = if ed.as_text {
        t("Nguyễn Văn A")
    } else {
        t("ví dụ: 123, \"chuỗi\", true, null, [1, 2], {\"k\": 1}")
    };
    ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
        let r = ui.add(
            TextEdit::multiline(&mut ed.value)
                .code_editor()
                .desired_rows(6)
                .desired_width(f32::INFINITY)
                .hint_text(hint),
        );
        if std::mem::take(&mut ed.focus) {
            r.request_focus();
        }
    });
}
