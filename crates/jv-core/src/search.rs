//! Tìm trong toàn file (cả key lẫn value; tuỳ chọn không phân biệt hoa thường / bỏ dấu, xem
//! [`crate::matcher`]), hai chế độ ([`Query`]):
//! - gõ thường `abc` → chuỗi byte thô chứa `abc` ở bất cứ đâu;
//! - gõ trong ngoặc kép `"abc"` → **khớp chính xác**: một key, một chuỗi hay một số /
//!   `true` / `false` / `null` có giá trị đúng bằng `abc` (không khớp `xabc`, `abc1`).
//!
//! Tìm theo khối để báo tiến độ và huỷ được; các khối gối nhau `max_len - 1` byte
//! ([`Matcher::max_len`]) nên không bỏ sót kết quả nằm vắt qua ranh giới khối.

use std::sync::atomic::{AtomicBool, Ordering};

use memchr::memmem::Finder;

use crate::edit::quote;
use crate::error::{JvError, Result};
use crate::index::Span;
use crate::matcher::{Matcher, Options};
use crate::navigator::{ChildEntry, Locator, Navigator};
use crate::path::format_path;
use crate::preview::preview;
use crate::scan::{is_ws, ValueKind};

/// Kích thước khối mặc định khi tìm có tiến độ.
pub const DEFAULT_CHUNK: usize = 64 << 20;

/// Câu tìm kiếm đã phân tích.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Query {
    /// Chuỗi byte cần tìm; chế độ chính xác: nội dung đã escape như trong file (không có `"`).
    pub needle: Vec<u8>,
    /// Khớp chính xác cả token (key, chuỗi, số, literal) thay vì chuỗi con bất kỳ.
    pub exact: bool,
    /// Không phân biệt hoa thường.
    pub ignore_case: bool,
    /// Không phân biệt dấu tiếng Việt (`ha noi` khớp `Hà Nội`).
    pub ignore_accents: bool,
}

impl Query {
    /// `"abc"` (ngoặc kép hai đầu, bên trong không rỗng) → khớp chính xác `abc`; còn lại →
    /// chuỗi con nguyên văn. Phân biệt hoa thường và dấu (xem [`Query::ignore_case`],
    /// [`Query::ignore_accents`]).
    pub fn parse(text: &str) -> Self {
        let inner = text
            .strip_prefix('"')
            .and_then(|t| t.strip_suffix('"'))
            .filter(|t| !t.is_empty());
        let (needle, exact) = match inner {
            Some(inner) => {
                let quoted = quote(inner);
                (quoted.as_bytes()[1..quoted.len() - 1].to_vec(), true)
            }
            None => (text.as_bytes().to_vec(), false),
        };
        Self {
            needle,
            exact,
            ignore_case: false,
            ignore_accents: false,
        }
    }

    /// Đặt chế độ không phân biệt hoa thường.
    pub fn ignore_case(self, ignore_case: bool) -> Self {
        Self {
            ignore_case,
            ..self
        }
    }

    /// Đặt chế độ bỏ dấu.
    pub fn ignore_accents(self, ignore_accents: bool) -> Self {
        Self {
            ignore_accents,
            ..self
        }
    }

    fn matcher(&self) -> Matcher {
        let opts = Options {
            ignore_case: self.ignore_case,
            ignore_accents: self.ignore_accents,
        };
        Matcher::new(&self.needle, opts)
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
        let m = self.matcher();
        let mut loc = nav.locator();
        let mut accept = |i: usize, len: usize| match self.exact {
            true => is_exact(&mut loc, bytes, i, len),
            false => Ok(true),
        };
        find_matching_wrapping(bytes, &m, from, chunk, progress, cancel, &mut accept)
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
    /// Kiểu giá trị của nút đó.
    pub kind: ValueKind,
    /// Xem trước giá trị của nút đó (một dòng, ký tự điều khiển đã escape).
    pub preview: String,
}

impl Hit {
    /// Một dòng TSV `dòng<TAB>đường dẫn<TAB>xem trước` (không có xuống dòng cuối).
    pub fn tsv_row(&self) -> String {
        format!("{}\t{}\t{}", self.line, self.path, self.preview)
    }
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
        let m = self.matcher();
        // Một bộ định vị cho cả lượt quét: offset tăng dần nên không phải đi lại từ gốc.
        let mut loc = nav.locator();
        let (mut resume, mut line, mut counted) = (0u64, 1u64, 0usize);
        let (mut last_node, mut hits) = (None, 0);
        // Mọi việc nằm trong `accept`; trả `true` (dừng quét) khi đã có kết quả thứ `limit + 1`.
        let mut accept = |i: usize, len: usize| {
            let at = i as u64;
            if at < resume {
                return Ok(false);
            }
            if self.exact && !is_exact(&mut loc, bytes, i, len)? {
                return Ok(false);
            }
            let entry = loc.locate(at)?;
            resume = resume_after(&entry, at);
            if last_node.replace(entry.start()) == Some(entry.start()) {
                return Ok(false);
            }
            if hits == limit {
                return Ok(true);
            }
            line += count_lines(&bytes[counted..i]);
            counted = i;
            on_hit(Hit {
                offset: at,
                line,
                path: format_path(&loc.path()),
                kind: entry.kind,
                preview: preview(nav, &entry, HIT_PREVIEW_CHARS),
            });
            hits += 1;
            Ok(false)
        };
        let range = 0..bytes.len();
        let more = find_matching_in_range(
            bytes,
            &m,
            range,
            DEFAULT_CHUNK,
            progress,
            cancel,
            &mut accept,
        )?;
        Ok(FindAll {
            hits,
            truncated: more.is_some(),
        })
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
    let e = loc.locate(i as u64)?;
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
    let m = Matcher::new(needle, Options::default());
    find_matching_in_range(
        bytes,
        &m,
        start..end,
        chunk,
        progress,
        cancel,
        &mut |_, _| Ok(true),
    )
}

/// Như [`find_in_range`] nhưng chỉ nhận chỗ khớp tại `i` dài `len` khi `accept(i, len)` đúng;
/// bỏ qua thì tìm tiếp từ `i + 1`.
fn find_matching_in_range(
    bytes: &[u8],
    m: &Matcher,
    range: std::ops::Range<usize>,
    chunk: usize,
    progress: &dyn Fn(u64),
    cancel: &AtomicBool,
    accept: &mut dyn FnMut(usize, usize) -> Result<bool>,
) -> Result<Option<u64>> {
    let (start, end) = (range.start, range.end);
    if m.is_empty() {
        return Ok(None);
    }
    let end = end.min(bytes.len());
    let chunk = chunk.max(m.max_len());
    let mut pos = start;
    while pos < end {
        if cancel.load(Ordering::Relaxed) {
            return Err(JvError::Cancelled);
        }
        let chunk_end = (pos + chunk).min(end);
        // Cho phép kết quả bắt đầu trước `chunk_end` nhưng kết thúc sau nó.
        let window_end = (chunk_end + m.max_len() - 1).min(bytes.len());
        let mut from = pos;
        while let Some((i, len)) = m.find(&bytes[from..window_end]) {
            let i = from + i;
            if i >= chunk_end {
                break;
            }
            if accept(i, len)? {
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
    let m = Matcher::new(needle, Options::default());
    find_matching_wrapping(bytes, &m, from, chunk, progress, cancel, &mut |_, _| {
        Ok(true)
    })
}

fn find_matching_wrapping(
    bytes: &[u8],
    m: &Matcher,
    from: u64,
    chunk: usize,
    progress: &dyn Fn(u64),
    cancel: &AtomicBool,
    accept: &mut dyn FnMut(usize, usize) -> Result<bool>,
) -> Result<Option<u64>> {
    let from = usize::try_from(from).unwrap_or(usize::MAX).min(bytes.len());
    let tail = from..bytes.len();
    let first = find_matching_in_range(bytes, m, tail, chunk, progress, cancel, accept)?;
    if first.is_some() {
        return Ok(first);
    }
    let done = (bytes.len() - from) as u64;
    let shifted = |p: u64| progress(done + p);
    find_matching_in_range(bytes, m, 0..from, chunk, &shifted, cancel, accept)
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
        let q = |n: &[u8], exact| Query {
            needle: n.to_vec(),
            exact,
            ignore_case: false,
            ignore_accents: false,
        };
        assert_eq!(Query::parse("abc"), q(b"abc", false));
        assert_eq!(Query::parse("\"abc\""), q(b"abc", true));
        assert_eq!(Query::parse("\"a\"b\""), q(br#"a\"b"#, true));
        assert_eq!(Query::parse("\"\""), q(b"\"\"", false));
        assert_eq!(Query::parse("\""), q(b"\"", false));
        assert!(Query::parse("x").ignore_case(true).ignore_case);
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
        all_with(json, Query::parse(query), limit)
    }

    fn paths(json: &str, query: Query) -> Vec<String> {
        all_with(json, query, 100)
            .0
            .into_iter()
            .map(|h| h.1)
            .collect()
    }

    fn all_with(json: &str, query: Query, limit: usize) -> (Vec<(u64, String, String)>, FindAll) {
        use crate::index::StructuralIndex;
        use std::sync::Arc;
        let bytes = json.as_bytes().to_vec();
        let index = StructuralIndex::build(&bytes, &|_| {}, &no_cancel()).unwrap();
        let nav = Navigator::new(Arc::new(bytes), Arc::new(index), 2);
        let mut hits = Vec::new();
        let summary = query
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
    fn ignore_accents_in_both_modes() {
        let nfd = "Ha\u{300} No\u{323}\u{302}i";
        let j = format!(
            r#"{{"a":"Hà Nội","b":"{nfd}","c":"ha noi 2","Đà Nẵng":1,"d":"Hải","e":"HÀ NỘI"}}"#
        );
        let q = |t: &str| Query::parse(t).ignore_case(true).ignore_accents(true);
        assert_eq!(paths(&j, q("ha noi")), ["$.a", "$.b", "$.c", "$.e"]);
        assert_eq!(paths(&j, q("\"ha noi\"")), ["$.a", "$.b", "$.e"]);
        assert_eq!(paths(&j, q("\"da nang\"")), ["$['Đà Nẵng']"]);
        let accents_only = Query::parse("Ha Noi").ignore_accents(true);
        assert_eq!(paths(&j, accents_only), ["$.a", "$.b"]);
        // Khối nhỏ: chỗ khớp NFD dài hơn câu tìm vẫn không bị cắt ở ranh giới khối.
        let bytes = j.as_bytes();
        let m = q("noi").matcher();
        for chunk in 1..12 {
            let mut found = Vec::new();
            let mut accept = |i: usize, len: usize| {
                found.push((i, len));
                Ok(false)
            };
            let range = 0..bytes.len();
            find_matching_in_range(bytes, &m, range, chunk, &|_| {}, &no_cancel(), &mut accept)
                .unwrap();
            let texts: Vec<&str> = found.iter().map(|&(i, n)| &j[i..i + n]).collect();
            assert_eq!(
                texts,
                ["Nội", "No\u{323}\u{302}i", "noi", "NỘI"],
                "khối {chunk}"
            );
        }
    }

    #[test]
    fn ignore_case_in_both_modes() {
        let j = r#"{"TP":"HÀ NỘI","tp":"Hà Nội 2","x":"hà nội","Đà":"đà nẵng"}"#;
        let q = |t: &str| Query::parse(t).ignore_case(true);
        assert_eq!(paths(j, q("hà nội")), ["$.TP", "$.tp", "$.x"]);
        assert_eq!(
            paths(j, Query::parse("hà nội")),
            ["$.x"],
            "mặc định phân biệt"
        );
        assert_eq!(
            paths(j, q("\"HÀ NỘI\"")),
            ["$.TP", "$.x"],
            "chính xác: bỏ \"Hà Nội 2\""
        );
        assert_eq!(
            paths(j, q("\"tp\"")),
            ["$.TP", "$.tp"],
            "khoá cũng không phân biệt"
        );
        assert_eq!(
            paths(j, q("ĐÀ")),
            ["$['Đà']"],
            "khoá và giá trị cùng nút: một kết quả"
        );
        let mut nav_hits = 0;
        let bytes = j.as_bytes();
        let index = crate::index::StructuralIndex::build(bytes, &|_| {}, &no_cancel()).unwrap();
        let nav = Navigator::new(
            std::sync::Arc::new(bytes.to_vec()),
            std::sync::Arc::new(index),
            2,
        );
        let mut from = 0;
        while let Some(i) = q("NỘI")
            .find_wrapping(&nav, from, 8, &|_| {}, &no_cancel())
            .unwrap()
        {
            if i < from {
                break;
            }
            nav_hits += 1;
            from = i + 1;
        }
        assert_eq!(
            nav_hits, 3,
            "F3 tìm tiếp cũng không phân biệt (khối nhỏ, gối ranh giới)"
        );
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
