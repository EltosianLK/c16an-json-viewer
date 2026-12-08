//! Sửa dữ liệu JSON bằng **bản vá** trên byte: sửa giá trị, đổi tên khoá, xoá, thêm phần tử.
//!
//! Mỗi thao tác tạo một [`Patch`] "thay `old` tại `start` bằng `new`", nhỏ và tự đảo ngược
//! được ([`Patch::inverse`]) nên hoàn tác / làm lại chỉ là áp bản vá ngược / xuôi
//! ([`History`]). Định dạng xung quanh (thụt lề, khoảng trắng, thứ tự khoá, cách viết số)
//! được giữ nguyên; phần tử thêm mới bắt chước khoảng trắng của phần tử bên cạnh.
//!
//! Giá trị người dùng nhập được kiểm tra chặt chẽ (RFC 8259) trước khi tạo bản vá (Fail Fast),
//! nên file JSON hợp lệ sau khi sửa vẫn hợp lệ.

use std::io::Write;
use std::path::Path;
use std::sync::atomic::AtomicBool;

use crate::error::{JvError, Result};
use crate::format;
use crate::index::Span;
use crate::navigator::ChildEntry;
use crate::output;
use crate::scan::is_ws;

/// BOM UTF-8, ghi lại đầu file khi lưu nếu file gốc có.
const UTF8_BOM: &[u8] = b"\xEF\xBB\xBF";

/// Thay `old` (đang nằm tại `start`) bằng `new`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Patch {
    /// Offset bắt đầu vùng thay.
    pub start: u64,
    /// Byte cũ (phải khớp dữ liệu hiện tại khi áp).
    pub old: Vec<u8>,
    /// Byte mới.
    pub new: Vec<u8>,
    /// Offset cần chọn trên cây **trước** khi áp (để hoàn tác quay về đúng chỗ).
    pub focus_old: u64,
    /// Offset cần chọn trên cây **sau** khi áp (giá trị vừa sửa / phần tử vừa thêm).
    pub focus_new: u64,
}

impl Patch {
    /// Áp bản vá lên `bytes`, trả dữ liệu mới. Từ chối nếu `old` không khớp (dữ liệu đã đổi).
    pub fn apply(&self, bytes: &[u8]) -> Result<Vec<u8>> {
        let start = usize::try_from(self.start).map_err(|_| stale())?;
        let end = start.checked_add(self.old.len()).ok_or_else(stale)?;
        if bytes.get(start..end) != Some(self.old.as_slice()) {
            return Err(stale());
        }
        let mut out = Vec::with_capacity(bytes.len() - self.old.len() + self.new.len());
        out.extend_from_slice(&bytes[..start]);
        out.extend_from_slice(&self.new);
        out.extend_from_slice(&bytes[end..]);
        Ok(out)
    }

    /// Bản vá ngược: áp sau `self` sẽ trả lại dữ liệu ban đầu.
    pub fn inverse(&self) -> Patch {
        Patch {
            start: self.start,
            old: self.new.clone(),
            new: self.old.clone(),
            focus_old: self.focus_new,
            focus_new: self.focus_old,
        }
    }
}

fn stale() -> JvError {
    refused("dữ liệu đã thay đổi so với lúc tạo bản vá")
}

fn refused(reason: &'static str) -> JvError {
    JvError::EditRefused { reason }
}

/// Kiểm tra `text` là **một** giá trị JSON hợp lệ (RFC 8259), trả bản đã cắt khoảng trắng hai
/// đầu. Lỗi mang offset tính trong `text` (dùng [`crate::location::Diagnostic`] để báo dòng/cột).
pub fn check_value(text: &str) -> Result<&str> {
    format::validate(text.as_bytes(), &|_| {}, &AtomicBool::new(false))?;
    Ok(text.trim_matches(|c: char| c.is_ascii() && is_ws(c as u8)))
}

/// Chuỗi JSON (có ngoặc kép) biểu diễn `s`: escape `"`, `\` và ký tự điều khiển.
pub fn quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if u32::from(c) < 0x20 => out.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn slice(bytes: &[u8], from: u64, to: u64) -> Result<&[u8]> {
    let range =
        usize::try_from(from).map_err(|_| stale())?..usize::try_from(to).map_err(|_| stale())?;
    bytes.get(range).ok_or_else(stale)
}

fn replace(bytes: &[u8], from: u64, to: u64, new: Vec<u8>, focus_new: u64) -> Result<Patch> {
    Ok(Patch {
        start: from,
        old: slice(bytes, from, to)?.to_vec(),
        new,
        focus_old: from,
        focus_new,
    })
}

/// Thay giá trị của `entry` bằng `text` (một giá trị JSON hợp lệ).
pub fn set_value(bytes: &[u8], entry: &ChildEntry, text: &str) -> Result<Patch> {
    let text = check_value(text)?;
    let v = entry.value;
    replace(bytes, v.start, v.end, text.as_bytes().to_vec(), v.start)
}

/// Đổi tên khoá của `entry` (con của object) thành `key` (văn bản thường, tự escape).
pub fn rename_key(bytes: &[u8], entry: &ChildEntry, key: &str) -> Result<Patch> {
    let k = entry
        .key
        .ok_or_else(|| refused("phần tử của mảng không có tên khoá"))?;
    replace(bytes, k.start, k.end, quote(key).into_bytes(), k.start)
}

/// Offset sau khoảng trắng bắt đầu từ `pos`.
fn ws_end(bytes: &[u8], mut pos: usize) -> usize {
    while bytes.get(pos).is_some_and(|&c| is_ws(c)) {
        pos += 1;
    }
    pos
}

/// Offset đầu dải khoảng trắng kết thúc tại `pos`.
fn ws_start(bytes: &[u8], mut pos: usize) -> usize {
    while pos > 0 && is_ws(bytes[pos - 1]) {
        pos -= 1;
    }
    pos
}

fn to_usize(x: u64) -> Result<usize> {
    usize::try_from(x).map_err(|_| stale())
}

/// Xoá `entry` khỏi container chứa nó, kèm dấu phẩy và khoảng trắng phân cách thích hợp:
/// `[1, 2, 3]` xoá `2` → `[1, 3]`; xoá `3` → `[1, 2]`; xoá phần tử duy nhất → `[]`.
pub fn delete(bytes: &[u8], entry: &ChildEntry) -> Result<Patch> {
    let start = to_usize(entry.start())?;
    let end = to_usize(entry.value.end)?;
    let after = ws_end(bytes, end);
    let before = ws_start(bytes, start);
    let (from, to) = match (bytes.get(after), before.checked_sub(1).map(|i| bytes[i])) {
        // Có phần tử phía sau: bỏ cả dấu phẩy và khoảng trắng tới phần tử đó.
        (Some(b','), _) => (start, ws_end(bytes, after + 1)),
        // Phần tử cuối: bỏ dấu phẩy phía trước.
        (_, Some(b',')) => (before - 1, end),
        // Phần tử duy nhất: bỏ cả khoảng trắng đầu container.
        (_, Some(b'[' | b'{')) => (before, end),
        _ => return Err(refused("không xoá được giá trị gốc")),
    };
    replace(bytes, from as u64, to as u64, Vec::new(), from as u64)
}

/// Khoảng trắng sau dấu phẩy để đặt trước phần tử mới, bắt chước phần tử `[start, end)`:
/// khoảng trắng trước nó nếu trước nó là dấu phẩy, nếu không (phần tử đầu) thì khoảng trắng
/// sau dấu phẩy kế tiếp; phần tử duy nhất thì giữ khoảng trắng trước nó.
fn separator_ws(bytes: &[u8], before: usize, start: usize, end: usize) -> &[u8] {
    if before > 0 && bytes[before - 1] == b',' {
        return &bytes[before..start];
    }
    let after = ws_end(bytes, end);
    if bytes.get(after) == Some(&b',') {
        return &bytes[after + 1..ws_end(bytes, after + 1)];
    }
    &bytes[before..start]
}

/// Phần tử mới dạng văn bản: `value` (mảng) hoặc `"key": value` (object, dấu hai chấm
/// theo mẫu `colon`).
fn member(key: Option<&str>, colon: &[u8], text: &str) -> Result<Vec<u8>> {
    let text = check_value(text)?;
    let mut m = Vec::new();
    if let Some(key) = key {
        m.extend_from_slice(quote(key).as_bytes());
        m.extend_from_slice(colon);
    }
    m.extend_from_slice(text.as_bytes());
    Ok(m)
}

/// Thêm phần tử ngay sau `entry` (cùng container). `key` bắt buộc khi container là object
/// (tức `entry.key` có), bỏ qua khi là mảng. Khoảng trắng bắt chước `entry`.
pub fn insert_after(
    bytes: &[u8],
    entry: &ChildEntry,
    key: Option<&str>,
    text: &str,
) -> Result<Patch> {
    let start = to_usize(entry.start())?;
    let before = ws_start(bytes, start);
    let in_object = entry.key.is_some();
    let key = match (in_object, key) {
        (true, None) => return Err(refused("cần tên khoá cho phần tử của object")),
        (true, Some(k)) => Some(k),
        (false, _) => None,
    };
    if !matches!(
        before.checked_sub(1).map(|i| bytes[i]),
        Some(b',' | b'[' | b'{')
    ) {
        return Err(refused("giá trị gốc không có phần tử cùng cấp"));
    }
    let colon = match entry.key {
        Some(k) => slice(bytes, k.end, entry.value.start)?,
        None => &[],
    };
    let ws = separator_ws(bytes, before, start, to_usize(entry.value.end)?);
    let mut new = Vec::from(&b","[..]);
    new.extend_from_slice(ws);
    let focus = entry.value.end + new.len() as u64;
    new.extend(member(key, colon, text)?);
    let at = entry.value.end;
    replace(bytes, at, at, new, focus)
}

/// Thêm phần tử đầu tiên vào container **rỗng** `container` (span của `{}` / `[]`).
pub fn insert_into_empty(
    bytes: &[u8],
    container: Span,
    key: Option<&str>,
    text: &str,
) -> Result<Patch> {
    let inner = slice(bytes, container.start, container.end)?;
    let is_object = match inner.first() {
        Some(b'{') => true,
        Some(b'[') => false,
        _ => return Err(refused("không phải object hay mảng")),
    };
    if inner[1..inner.len().saturating_sub(1)]
        .iter()
        .any(|&c| !is_ws(c))
    {
        return Err(refused("container không rỗng"));
    }
    let key = match (is_object, key) {
        (true, None) => return Err(refused("cần tên khoá cho phần tử của object")),
        (true, k) => k,
        (false, _) => None,
    };
    let new = member(key, b": ", text)?;
    let at = container.start + 1;
    replace(bytes, at, container.end - 1, new, at)
}

/// Lịch sử sửa: hoàn tác / làm lại và trạng thái "đã lưu".
///
/// Áp bản vá tốn thời gian (dựng lại chỉ mục), nên lịch sử tách hai bước: lấy bản vá cần áp
/// ([`History::undo_patch`]) rồi xác nhận khi áp xong ([`History::commit_undo`]).
#[derive(Debug, Clone)]
pub struct History {
    done: Vec<Patch>,
    undone: Vec<Patch>,
    /// Số bản vá đã áp tại lần lưu gần nhất; `None` nếu trạng thái đó không còn đạt tới được.
    saved: Option<usize>,
}

impl Default for History {
    fn default() -> Self {
        Self {
            done: Vec::new(),
            undone: Vec::new(),
            saved: Some(0),
        }
    }
}

impl History {
    /// Ghi nhận bản vá vừa áp; xoá danh sách làm lại.
    pub fn record(&mut self, patch: Patch) {
        if self.saved.is_some_and(|s| s > self.done.len()) {
            self.saved = None;
        }
        self.done.push(patch);
        self.undone.clear();
    }

    /// Bản vá cần áp để hoàn tác thao tác gần nhất.
    pub fn undo_patch(&self) -> Option<Patch> {
        self.done.last().map(Patch::inverse)
    }

    /// Xác nhận đã hoàn tác.
    pub fn commit_undo(&mut self) {
        if let Some(p) = self.done.pop() {
            self.undone.push(p);
        }
    }

    /// Bản vá cần áp để làm lại thao tác vừa hoàn tác.
    pub fn redo_patch(&self) -> Option<Patch> {
        self.undone.last().cloned()
    }

    /// Xác nhận đã làm lại.
    pub fn commit_redo(&mut self) {
        if let Some(p) = self.undone.pop() {
            self.done.push(p);
        }
    }

    /// Đánh dấu trạng thái hiện tại là đã lưu.
    pub fn mark_saved(&mut self) {
        self.saved = Some(self.done.len());
    }

    /// Có thay đổi chưa lưu.
    pub fn is_dirty(&self) -> bool {
        self.saved != Some(self.done.len())
    }

    /// Có thao tác để hoàn tác.
    pub fn can_undo(&self) -> bool {
        !self.done.is_empty()
    }

    /// Có thao tác để làm lại.
    pub fn can_redo(&self) -> bool {
        !self.undone.is_empty()
    }
}

/// Ghi `bytes` (thêm BOM UTF-8 ở đầu nếu `bom`) ra `path` an toàn qua file tạm.
pub fn save(bytes: &[u8], bom: bool, path: &Path) -> Result<()> {
    output::write_atomically(path, |w| {
        let out = |e| JvError::Output { source: e };
        if bom {
            w.write_all(UTF8_BOM).map_err(out)?;
        }
        w.write_all(bytes).map_err(out)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::StructuralIndex;
    use crate::navigator::Navigator;
    use crate::path::{parse_path, resolve};
    use std::sync::Arc;

    fn entry(json: &str, path: &str) -> ChildEntry {
        let bytes = json.as_bytes().to_vec();
        let index = StructuralIndex::build(&bytes, &|_| {}, &AtomicBool::new(false)).unwrap();
        let nav = Navigator::new(Arc::new(bytes), Arc::new(index), 1000);
        resolve(&nav, &parse_path(path).unwrap()).unwrap()
    }

    /// Áp bản vá, kiểm tra kết quả, rồi kiểm tra bản vá ngược trả lại nguyên văn.
    fn check(json: &str, make: impl Fn(&[u8]) -> Result<Patch>, expected: &str) -> Patch {
        let p = make(json.as_bytes()).unwrap();
        let out = p.apply(json.as_bytes()).unwrap();
        assert_eq!(String::from_utf8(out.clone()).unwrap(), expected);
        assert_eq!(p.inverse().apply(&out).unwrap(), json.as_bytes());
        p
    }

    #[test]
    fn set_value_keeps_surrounding_format() {
        let j = "{\n  \"a\": 1,\n  \"b\": [true]\n}";
        let e = entry(j, "$.b");
        let p = check(
            j,
            |b| set_value(b, &e, "  {\"x\": null}\n"),
            "{\n  \"a\": 1,\n  \"b\": {\"x\": null}\n}",
        );
        assert_eq!(p.focus_new, e.value.start);
    }

    #[test]
    fn invalid_value_is_refused_with_offset_in_text() {
        let e = entry("[1]", "$[0]");
        let err = set_value(b"[1]", &e, "[1,,2]").unwrap_err();
        assert_eq!(err.offset(), Some(3));
        assert!(set_value(b"[1]", &e, "").is_err());
        assert!(set_value(b"[1]", &e, "1 2").is_err());
    }

    #[test]
    fn rename_key_escapes() {
        let j = r#"{"a": 1}"#;
        let e = entry(j, "$.a");
        check(
            j,
            |b| rename_key(b, &e, "tên \"mới\"\n"),
            r#"{"tên \"mới\"\n": 1}"#,
        );
        let arr = entry("[1]", "$[0]");
        assert!(matches!(
            rename_key(b"[1]", &arr, "x"),
            Err(JvError::EditRefused { .. })
        ));
    }

    #[test]
    fn delete_middle_last_only() {
        let j = "[\n  1,\n  2,\n  3\n]";
        check(j, |b| delete(b, &entry(j, "$[1]")), "[\n  1,\n  3\n]");
        check(j, |b| delete(b, &entry(j, "$[2]")), "[\n  1,\n  2\n]");
        check(j, |b| delete(b, &entry(j, "$[0]")), "[\n  2,\n  3\n]");
        let o = r#"{"a": {"k": 1}}"#;
        check(o, |b| delete(b, &entry(o, "$.a.k")), r#"{"a": {}}"#);
        check(o, |b| delete(b, &entry(o, "$.a")), r#"{}"#);
        assert!(
            delete(o.as_bytes(), &entry(o, "$")).is_err(),
            "không xoá gốc"
        );
    }

    #[test]
    fn insert_after_mimics_whitespace() {
        let j = "[\n  1,\n  2\n]";
        let p = check(
            j,
            |b| insert_after(b, &entry(j, "$[0]"), None, "9"),
            "[\n  1,\n  9,\n  2\n]",
        );
        assert_eq!(p.focus_new, 9, "trỏ vào phần tử mới");
        check(
            j,
            |b| insert_after(b, &entry(j, "$[1]"), None, "9"),
            "[\n  1,\n  2,\n  9\n]",
        );
        let o = r#"{"a":1}"#;
        check(
            o,
            |b| insert_after(b, &entry(o, "$.a"), Some("b"), "[]"),
            r#"{"a":1,"b":[]}"#,
        );
        assert!(insert_after(o.as_bytes(), &entry(o, "$.a"), None, "1").is_err());
        assert!(insert_after(o.as_bytes(), &entry(o, "$"), None, "1").is_err());
    }

    #[test]
    fn insert_into_empty_containers() {
        let j = r#"{"a": [ ], "o": {}}"#;
        let a = entry(j, "$.a").value;
        check(
            j,
            |b| insert_into_empty(b, a, None, "1"),
            r#"{"a": [1], "o": {}}"#,
        );
        let o = entry(j, "$.o").value;
        check(
            j,
            |b| insert_into_empty(b, o, Some("k"), "true"),
            r#"{"a": [ ], "o": {"k": true}}"#,
        );
        let full = entry("[1]", "$").value;
        assert!(insert_into_empty(b"[1]", full, None, "2").is_err());
    }

    #[test]
    fn stale_patch_is_refused() {
        let p = set_value(b"[1]", &entry("[1]", "$[0]"), "2").unwrap();
        assert!(matches!(p.apply(b"[3]"), Err(JvError::EditRefused { .. })));
        assert!(p.apply(b"[").is_err());
    }

    #[test]
    fn history_tracks_dirty_undo_redo() {
        let p = set_value(b"[1]", &entry("[1]", "$[0]"), "2").unwrap();
        let mut h = History::default();
        assert!(!h.is_dirty() && !h.can_undo());
        h.record(p.clone());
        assert!(h.is_dirty());
        assert_eq!(h.undo_patch(), Some(p.inverse()));
        h.commit_undo();
        assert!(!h.is_dirty(), "hoàn tác về đúng trạng thái đã lưu");
        assert_eq!(h.redo_patch(), Some(p.clone()));
        h.commit_redo();
        h.mark_saved();
        assert!(!h.is_dirty());
        h.commit_undo();
        h.record(p);
        assert!(h.is_dirty(), "trạng thái đã lưu không còn đạt tới được");
        assert!(!h.can_redo());
    }

    #[test]
    fn save_restores_bom() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("a.json");
        save(b"[1]", true, &f).unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), b"\xEF\xBB\xBF[1]");
        save(b"[2]", false, &f).unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), b"[2]");
    }

    #[test]
    fn quote_control_chars() {
        assert_eq!(quote("a\u{1}b\\"), r#""a\u0001b\\""#);
    }
}
