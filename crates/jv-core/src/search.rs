//! Tìm trong toàn file (phân biệt hoa thường, cả key lẫn value), hai chế độ ([`Query`]):
//! - gõ thường `abc` → chuỗi byte thô chứa `abc` ở bất cứ đâu;
//! - gõ trong ngoặc kép `"abc"` → **khớp chính xác**: một key, một chuỗi hay một số /
//!   `true` / `false` / `null` có giá trị đúng bằng `abc` (không khớp `xabc`, `abc1`).
//!
//! Tìm theo khối để báo tiến độ và huỷ được; các khối gối nhau `needle.len() - 1`
//! byte nên không bỏ sót kết quả nằm vắt qua ranh giới khối.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};

use memchr::memmem::Finder;

use crate::edit::quote;
use crate::error::{JvError, Result};
use crate::index::Span;
use crate::navigator::{ChildEntry, Locator, Navigator};
use crate::path::format_path;
use crate::preview::preview;
use crate::scan::{is_ws, ValueKind};

/// Kích thước khối mặc định khi tìm có tiến độ.
pub const DEFAULT_CHUNK: usize = 64 << 20;

/// Câu tìm kiếm đã phân tích.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Query {
    /// Chứa chuỗi byte này ở bất cứ đâu.
    Contains(Vec<u8>),
    /// Khớp chính xác cả token; byte là nội dung đã escape như trong file (không có `"`).
    Exact(Vec<u8>),
}

impl Query {
    /// `"abc"` (ngoặc kép hai đầu, bên trong không rỗng) → [`Query::Exact`]; còn lại →
    /// [`Query::Contains`] nguyên văn.
    pub fn parse(text: &str) -> Self {
        let inner = text
            .strip_prefix('"')
            .and_then(|t| t.strip_suffix('"'))
            .filter(|t| !t.is_empty());
        match inner {
            Some(inner) => {
                let quoted = quote(inner);
                Self::Exact(quoted.as_bytes()[1..quoted.len() - 1].to_vec())
            }
            None => Self::Contains(text.as_bytes().to_vec()),
        }
    }

    /// Chuỗi byte cần tìm thô (ứng viên).
    pub fn needle(&self) -> &[u8] {
        match self {
            Self::Contains(n) | Self::Exact(n) => n,
        }
    }

    /// Tìm từ `from`, hết file thì quay vòng về đầu (xem [`find_wrapping`]).
    pub fn find_wrapping(
        &self,
        nav: &Navigator,
        from: u64,
        chunk: usize,
        progress: &dyn Fn(u64),
        cancel: &AtomicBool,
    ) -> Result<Option<u64>> {
        let bytes = nav.bytes();
        match self {
            Self::Contains(n) => find_wrapping(bytes, n, from, chunk, progress, cancel),
            Self::Exact(n) => {
                let mut loc = nav.locator();
                let mut accept = |i: usize| is_exact(&mut loc, bytes, i, n.len());
                find_matching_wrapping(bytes, n, from, chunk, progress, cancel, &mut accept)
            }
        }
    }
}

/// Số kết quả tối đa của "Tìm tất cả" (tránh treo máy khi tìm từ quá phổ biến).
pub const FIND_ALL_LIMIT: usize = 10_000;
/// Số ký tự xem trước giá trị của mỗi kết quả.
const HIT_PREVIEW_CHARS: usize = 120;

/// Một kết quả "Tìm tất cả".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    /// Offset chỗ khớp.
    pub offset: u64,
    /// Dòng (đếm từ 1) chứa chỗ khớp.
    pub line: u64,
    /// JSONPath của nút chứa chỗ khớp.
    pub path: String,
    /// Xem trước giá trị của nút đó.
    pub preview: String,
}

/// Tổng kết "Tìm tất cả".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FindAll {
    /// Số kết quả đã gửi.
    pub hits: usize,
    /// Dừng vì đạt giới hạn (còn kết quả chưa liệt kê).
    pub truncated: bool,
}

impl Query {
    /// Tìm mọi nút khớp từ đầu tới cuối file, gửi từng kết quả qua `on_hit` theo thứ tự.
    /// Nhiều chỗ khớp trong cùng một nút chỉ tính một lần. Dừng sau `limit` kết quả.
    pub fn find_all(
        &self,
        nav: &Navigator,
        limit: usize,
        progress: &dyn Fn(u64),
        cancel: &AtomicBool,
        on_hit: &mut dyn FnMut(Hit),
    ) -> Result<FindAll> {
        let bytes = nav.bytes();
        let needle = self.needle();
        // Một bộ định vị cho cả lần duyệt: offset tăng dần nên gần như không phải đi lại
        // từ gốc (tránh quét lại chuỗi rất dài / container lớn đứng trước ở mỗi kết quả).
        let loc = RefCell::new(nav.locator());
        let mut accept = |i: usize| match self {
            Self::Contains(_) => Ok(true),
            Self::Exact(n) => is_exact(&mut loc.borrow_mut(), bytes, i, n.len()),
        };
        let (mut pos, mut line, mut counted) = (0usize, 1u64, 0usize);
        let mut last_node = None;
        let mut hits = 0;
        loop {
            let shifted = |p: u64| progress(pos as u64 + p);
            let range = pos..bytes.len();
            let found = find_matching_in_range(
                bytes,
                needle,
                range,
                DEFAULT_CHUNK,
                &shifted,
                cancel,
                &mut accept,
            )?;
            let Some(i) = found.map(|i| i as usize) else {
                return Ok(FindAll::done(hits, false));
            };
            let mut loc = loc.borrow_mut();
            let (entry, path) = loc.locate(i as u64)?;
            // Bỏ qua phần còn lại của khoá / giá trị vô hướng vừa khớp: một nút một kết quả,
            // và chuỗi rất dài nhiều chỗ khớp không phải định vị lại từ gốc mỗi lần.
            pos = resume_after(&entry, i as u64) as usize;
            if last_node == Some(entry.start()) {
                continue;
            }
            last_node = Some(entry.start());
            if hits == limit {
                return Ok(FindAll::done(hits, true));
            }
            line += count_lines(&bytes[counted..i]);
            counted = i;
            on_hit(Hit {
                offset: i as u64,
                line,
                path: format_path(path),
                preview: preview(nav, &entry, HIT_PREVIEW_CHARS),
            });
            hits += 1;
        }
    }
}

impl FindAll {
    fn done(hits: usize, truncated: bool) -> Self {
        Self { hits, truncated }
    }
}

/// Chỗ tìm tiếp sau khi khớp tại `at` trong `entry`: khớp trong khoá hoặc giá trị vô hướng thì
/// bỏ qua phần còn lại của nó (một nút một kết quả; chuỗi rất dài nhiều chỗ khớp chỉ định vị
/// một lần), khớp ở container (dấu ngoặc / khoảng trắng) thì tìm tiếp ngay sau.
fn resume_after(entry: &ChildEntry, at: u64) -> u64 {
    match entry.key {
        Some(k) if k.contains(at) => k.end,
        _ if !entry.is_container() => entry.value.end,
        _ => at + 1,
    }
}

fn count_lines(b: &[u8]) -> u64 {
    memchr::memchr_iter(b'\n', b).count() as u64
}

/// Ứng viên tại `i` (dài `len`) là cả một token: key / chuỗi (có `"` hai bên) hoặc
/// số / literal (giữa các dấu phân cách). Lọc nhanh bằng byte lân cận rồi mới xác minh
/// bằng cấu trúc (loại trường hợp như `","` nằm giữa hai chuỗi).
fn is_exact(loc: &mut Locator, b: &[u8], i: usize, len: usize) -> Result<bool> {
    let before = i.checked_sub(1).map(|p| b[p]);
    let after = b.get(i + len).copied();
    let quoted = before == Some(b'"') && after == Some(b'"');
    let bare = before.is_none_or(|c| is_ws(c) || matches!(c, b'[' | b':' | b','))
        && after.is_none_or(|c| is_ws(c) || matches!(c, b']' | b'}' | b','));
    if !quoted && !bare {
        return Ok(false);
    }
    let e = loc.entry_at(i as u64)?;
    let (start, end) = (i as u64, (i + len) as u64);
    Ok(if quoted {
        let token = Span {
            start: start - 1,
            end: end + 1,
        };
        e.key == Some(token) || (e.value == token && e.kind == ValueKind::String)
    } else {
        e.value == Span { start, end } && e.kind != ValueKind::String
    })
}

/// Vị trí đầu tiên của `needle` tại hoặc sau `from` (không tiến độ, không huỷ).
pub fn find_next(bytes: &[u8], needle: &[u8], from: u64) -> Option<u64> {
    let from = usize::try_from(from).ok().filter(|&f| f <= bytes.len())?;
    Finder::new(needle)
        .find(&bytes[from..])
        .map(|i| (from + i) as u64)
}

/// Tìm `needle` bắt đầu trong `[start, end)`; gọi `progress(số byte đã quét)` sau
/// mỗi khối `chunk` byte, kiểm tra `cancel` trước mỗi khối.
pub fn find_in_range(
    bytes: &[u8],
    needle: &[u8],
    start: usize,
    end: usize,
    chunk: usize,
    progress: &dyn Fn(u64),
    cancel: &AtomicBool,
) -> Result<Option<u64>> {
    let range = start..end;
    find_matching_in_range(bytes, needle, range, chunk, progress, cancel, &mut |_| {
        Ok(true)
    })
}

/// Như [`find_in_range`] nhưng chỉ nhận vị trí `i` khi `accept(i)` đúng; bỏ qua thì tìm
/// tiếp từ `i + 1`.
fn find_matching_in_range(
    bytes: &[u8],
    needle: &[u8],
    range: std::ops::Range<usize>,
    chunk: usize,
    progress: &dyn Fn(u64),
    cancel: &AtomicBool,
    accept: &mut dyn FnMut(usize) -> Result<bool>,
) -> Result<Option<u64>> {
    let (start, end) = (range.start, range.end);
    if needle.is_empty() {
        return Ok(None);
    }
    let finder = Finder::new(needle);
    let end = end.min(bytes.len());
    let chunk = chunk.max(needle.len());
    let mut pos = start;
    while pos < end {
        if cancel.load(Ordering::Relaxed) {
            return Err(JvError::Cancelled);
        }
        let chunk_end = (pos + chunk).min(end);
        // Cho phép kết quả bắt đầu trước `chunk_end` nhưng kết thúc sau nó.
        let window_end = (chunk_end + needle.len() - 1).min(bytes.len());
        let mut from = pos;
        while let Some(i) = finder.find(&bytes[from..window_end]).map(|i| from + i) {
            if i >= chunk_end {
                break;
            }
            if accept(i)? {
                return Ok(Some(i as u64));
            }
            from = i + 1;
        }
        progress((chunk_end - start) as u64);
        pos = chunk_end;
    }
    Ok(None)
}

/// Tìm từ `from` tới cuối file; không thấy thì quay vòng tìm từ đầu tới `from`.
/// Tiến độ tính trên toàn bộ số byte đã quét (tối đa `bytes.len()`).
pub fn find_wrapping(
    bytes: &[u8],
    needle: &[u8],
    from: u64,
    chunk: usize,
    progress: &dyn Fn(u64),
    cancel: &AtomicBool,
) -> Result<Option<u64>> {
    find_matching_wrapping(bytes, needle, from, chunk, progress, cancel, &mut |_| {
        Ok(true)
    })
}

fn find_matching_wrapping(
    bytes: &[u8],
    needle: &[u8],
    from: u64,
    chunk: usize,
    progress: &dyn Fn(u64),
    cancel: &AtomicBool,
    accept: &mut dyn FnMut(usize) -> Result<bool>,
) -> Result<Option<u64>> {
    let from = usize::try_from(from).unwrap_or(usize::MAX).min(bytes.len());
    let tail = from..bytes.len();
    let first = find_matching_in_range(bytes, needle, tail, chunk, progress, cancel, accept)?;
    if first.is_some() {
        return Ok(first);
    }
    let done = (bytes.len() - from) as u64;
    let shifted = |p: u64| progress(done + p);
    find_matching_in_range(bytes, needle, 0..from, chunk, &shifted, cancel, accept)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn no_cancel() -> AtomicBool {
        AtomicBool::new(false)
    }

    #[test]
    fn find_next_basic() {
        let b = br#"{"ab":"xab"}"#;
        assert_eq!(find_next(b, b"ab", 0), Some(2));
        assert_eq!(find_next(b, b"ab", 3), Some(8));
        assert_eq!(find_next(b, b"ab", 9), None);
        assert_eq!(find_next(b, b"ab", 999), None);
        assert_eq!(find_next(b, b"AB", 0), None, "phân biệt hoa thường");
    }

    #[test]
    fn match_across_chunk_boundary_is_found() {
        let needle = "Việ".as_bytes(); // 5 byte, có ký tự nhiều byte
        let mut b = vec![b'.'; 100];
        b[48..53].copy_from_slice(needle);
        for chunk in [1, 7, 10, 50, 51, 1000] {
            let got = find_in_range(&b, needle, 0, b.len(), chunk, &|_| {}, &no_cancel());
            assert_eq!(got.unwrap(), Some(48), "chunk {chunk}");
        }
    }

    #[test]
    fn range_end_limits_match_start_only() {
        let b = b"....needle..";
        // Bắt đầu tại 4 < end=5 → tìm thấy dù kết thúc sau end.
        assert_eq!(
            find_in_range(b, b"needle", 0, 5, 2, &|_| {}, &no_cancel()).unwrap(),
            Some(4)
        );
        assert_eq!(
            find_in_range(b, b"needle", 0, 4, 2, &|_| {}, &no_cancel()).unwrap(),
            None
        );
    }

    #[test]
    fn wrapping_search_and_progress() {
        let b = b"abc....abc....";
        let calls = RefCell::new(Vec::new());
        let progress = |p: u64| calls.borrow_mut().push(p);
        assert_eq!(
            find_wrapping(b, b"abc", 1, 4, &progress, &no_cancel()).unwrap(),
            Some(7)
        );
        assert_eq!(
            find_wrapping(b, b"abc", 8, 4, &progress, &no_cancel()).unwrap(),
            Some(0)
        );
        assert_eq!(
            find_wrapping(b, b"zzz", 5, 4, &progress, &no_cancel()).unwrap(),
            None
        );
        let last = *calls.borrow().last().unwrap();
        assert_eq!(last, b.len() as u64, "quét hết file khi không thấy");
    }

    fn exact(json: &str, query: &str, from: u64) -> Option<u64> {
        use crate::index::StructuralIndex;
        use std::sync::Arc;
        let bytes = json.as_bytes().to_vec();
        let index = StructuralIndex::build(&bytes, &|_| {}, &no_cancel()).unwrap();
        let nav = Navigator::new(Arc::new(bytes), Arc::new(index), 2);
        Query::parse(query)
            .find_wrapping(&nav, from, 4, &|_| {}, &no_cancel())
            .unwrap()
    }

    #[test]
    fn query_parse() {
        assert_eq!(Query::parse("abc"), Query::Contains(b"abc".to_vec()));
        assert_eq!(Query::parse("\"abc\""), Query::Exact(b"abc".to_vec()));
        assert_eq!(Query::parse("\"a\"b\""), Query::Exact(br#"a\"b"#.to_vec()));
        assert_eq!(Query::parse("\"\""), Query::Contains(b"\"\"".to_vec()));
        assert_eq!(Query::parse("\""), Query::Contains(b"\"".to_vec()));
    }

    #[test]
    fn exact_matches_whole_strings_and_keys_only() {
        let j = r#"{"ma": "KH0001", "x": ["KH00012", "KH0001"], "KH0001": 1}"#;
        let second = j.rfind("\"KH0001\"").unwrap() as u64 + 1;
        let first = j.find("\"KH0001\"").unwrap() as u64 + 1;
        assert_eq!(exact(j, "\"KH0001\"", 0), Some(first));
        let in_array = j[first as usize + 1..].find("\"KH0001\"").unwrap() as u64 + first + 2;
        assert_eq!(
            exact(j, "\"KH0001\"", first + 1),
            Some(in_array),
            "bỏ qua KH00012"
        );
        assert_eq!(
            exact(j, "\"KH0001\"", in_array + 1),
            Some(second),
            "khoá cũng khớp"
        );
        assert_eq!(exact(j, "\"KH000\"", 0), None);
    }

    #[test]
    fn exact_numbers_and_literals() {
        let j = "[3000, 300, -300, \"300\", true, 300]";
        assert_eq!(exact(j, "\"300\"", 0), Some(7), "bỏ qua 3000");
        assert_eq!(
            exact(j, "\"300\"", 8),
            Some(19),
            "bỏ qua -300; chuỗi \"300\" khớp"
        );
        assert_eq!(exact(j, "\"300\"", 20), Some(31));
        assert_eq!(exact(j, "\"true\"", 0), Some(25));
    }

    #[test]
    fn exact_rejects_separator_between_strings() {
        // `","` nằm giữa hai chuỗi trông như chuỗi "," nhưng không phải.
        assert_eq!(exact(r#"["a","b"]"#, "\",\"", 0), None);
        assert_eq!(exact(r#"["a",","]"#, "\",\"", 0), Some(6));
    }

    fn all(json: &str, query: &str, limit: usize) -> (Vec<(u64, String, String)>, FindAll) {
        use crate::index::StructuralIndex;
        use std::sync::Arc;
        let bytes = json.as_bytes().to_vec();
        let index = StructuralIndex::build(&bytes, &|_| {}, &no_cancel()).unwrap();
        let nav = Navigator::new(Arc::new(bytes), Arc::new(index), 2);
        let mut hits = Vec::new();
        let summary = Query::parse(query)
            .find_all(&nav, limit, &|_| {}, &no_cancel(), &mut |h| {
                hits.push((h.line, h.path, h.preview))
            })
            .unwrap();
        (hits, summary)
    }

    #[test]
    fn find_all_lists_paths_lines_previews() {
        let j = "{\"a\": \"KH01 KH01\",\n \"b\": [\"x\", \"KH012\"],\n \"KH01\": 1}";
        let (hits, s) = all(j, "KH01", 100);
        let expected = [
            (1, "$.a".to_string(), "\"KH01 KH01\"".to_string()),
            (2, "$.b[1]".to_string(), "\"KH012\"".to_string()),
            (3, "$.KH01".to_string(), "1".to_string()),
        ];
        assert_eq!(hits, expected, "hai chỗ khớp trong $.a chỉ tính một");
        assert_eq!(
            s,
            FindAll {
                hits: 3,
                truncated: false
            }
        );
        let (exact, _) = all(j, "\"KH01\"", 100);
        assert_eq!(exact.len(), 1);
        assert_eq!(exact[0].1, "$.KH01");
    }

    #[test]
    fn find_all_stops_at_limit() {
        let (hits, s) = all("[1, 1, 1, 1]", "\"1\"", 2);
        assert_eq!(hits.len(), 2);
        assert_eq!(
            s,
            FindAll {
                hits: 2,
                truncated: true
            }
        );
        let (_, exact_limit) = all("[1, 1]", "\"1\"", 2);
        assert!(
            !exact_limit.truncated,
            "vừa đủ giới hạn thì không báo còn nữa"
        );
    }

    #[test]
    fn cancel_and_empty_needle() {
        let b = vec![b'x'; 1000];
        let cancelled = find_in_range(&b, b"y", 0, b.len(), 10, &|_| {}, &AtomicBool::new(true));
        assert!(matches!(cancelled, Err(JvError::Cancelled)));
        assert_eq!(
            find_in_range(&b, b"", 0, b.len(), 10, &|_| {}, &no_cancel()).unwrap(),
            None
        );
    }
}
