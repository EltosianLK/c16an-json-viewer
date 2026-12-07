//! `StructuralIndex` — chỉ mục cấu trúc một lượt, chỉ lưu container.
//!
//! Builder **không** validate đầy đủ ngữ pháp JSON (ví dụ `{"a" 1}` vẫn qua):
//! nó chỉ theo dõi chuỗi, dấu ngoặc và dấu phẩy để đạt tốc độ tối đa.
//! Lỗi cú pháp cục bộ được Navigator báo khi bung nút.

use std::sync::atomic::{AtomicBool, Ordering};

use crate::error::{JvError, Result};
use crate::scan::{scalar_end, skip_ws, string_end, value_kind, ValueKind};
use crate::Config;

/// Khoảng byte nửa mở `[start, end)` trong `FileSource::bytes()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Span {
    /// Offset byte đầu tiên.
    pub start: u64,
    /// Offset ngay sau byte cuối cùng.
    pub end: u64,
}

impl Span {
    /// Số byte của span.
    pub fn len(&self) -> u64 {
        self.end - self.start
    }

    /// `true` nếu span rỗng.
    pub fn is_empty(&self) -> bool {
        self.start == self.end
    }

    /// `true` nếu `offset` nằm trong `[start, end)`.
    pub fn contains(&self, offset: u64) -> bool {
        (self.start..self.end).contains(&offset)
    }
}

/// Loại container.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum ContainerKind {
    /// `{ … }`
    Object,
    /// `[ … ]`
    Array,
}

impl From<ContainerKind> for ValueKind {
    fn from(k: ContainerKind) -> Self {
        match k {
            ContainerKind::Object => ValueKind::Object,
            ContainerKind::Array => ValueKind::Array,
        }
    }
}

/// Một object/array trong file. Kích thước 32 byte.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Container {
    /// Offset của `{`/`[`.
    pub start: u64,
    /// Offset **sau** `}`/`]`.
    pub end: u64,
    /// Số phần tử (array) hoặc số cặp key-value (object).
    pub child_count: u64,
    /// Loại container.
    pub kind: ContainerKind,
}

impl Container {
    /// Span `[start, end)` của container.
    pub fn span(&self) -> Span {
        Span {
            start: self.start,
            end: self.end,
        }
    }
}

/// Giá trị gốc của file: container hoặc vô hướng.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RootValue {
    /// Loại giá trị gốc.
    pub kind: ValueKind,
    /// Vị trí giá trị gốc (không gồm whitespace bao quanh).
    pub span: Span,
}

/// Chỉ mục cấu trúc: danh sách container sắp xếp tăng dần theo `start`.
#[derive(Debug)]
pub struct StructuralIndex {
    containers: Vec<Container>,
    root: RootValue,
}

impl StructuralIndex {
    /// Lập chỉ mục với [`Config::default`]. Xem [`StructuralIndex::build_with_config`].
    pub fn build(bytes: &[u8], progress: &dyn Fn(u64), cancel: &AtomicBool) -> Result<Self> {
        Self::build_with_config(bytes, &Config::default(), progress, cancel)
    }

    /// Lập chỉ mục một lượt, không đệ quy.
    ///
    /// Gọi `progress(offset)` mỗi `cfg.progress_interval` byte và một lần cuối
    /// với `bytes.len()`; nếu `cancel` bật → [`JvError::Cancelled`].
    pub fn build_with_config(
        bytes: &[u8],
        cfg: &Config,
        progress: &dyn Fn(u64),
        cancel: &AtomicBool,
    ) -> Result<Self> {
        let start = skip_ws(bytes, 0);
        let first = *bytes.get(start).ok_or(JvError::NoRootValue)?;
        let mut containers = Vec::new();
        let (kind, end) = match first {
            b'{' | b'[' => {
                let ticker = Ticker::new(start, cfg.progress_interval, progress, cancel);
                let end = scan_containers(bytes, start, &mut containers, ticker)?;
                (value_kind(first).unwrap_or(ValueKind::Object), end)
            }
            b'}' | b']' => {
                return Err(JvError::UnexpectedClose {
                    offset: start as u64,
                })
            }
            b'"' => (ValueKind::String, string_end(bytes, start)?),
            c => {
                let kind = value_kind(c).ok_or(JvError::Syntax {
                    offset: start as u64,
                    expected: "giá trị JSON",
                })?;
                (kind, scalar_end(bytes, start))
            }
        };
        check_trailing(bytes, end)?;
        progress(bytes.len() as u64);
        containers.shrink_to_fit();
        let span = Span {
            start: start as u64,
            end: end as u64,
        };
        Ok(Self {
            containers,
            root: RootValue { kind, span },
        })
    }

    /// Tìm container có `start` đúng bằng offset (binary search).
    pub fn container_at(&self, start: u64) -> Option<&Container> {
        self.containers
            .binary_search_by_key(&start, |c| c.start)
            .ok()
            .map(|i| &self.containers[i])
    }

    /// Giá trị gốc.
    pub fn root(&self) -> RootValue {
        self.root
    }

    /// Số container (object + array) trong file.
    pub fn container_count(&self) -> usize {
        self.containers.len()
    }

    /// Toàn bộ container, sắp xếp theo `start`.
    pub fn containers(&self) -> &[Container] {
        &self.containers
    }

    /// RAM ước tính của index (byte).
    pub fn memory_bytes(&self) -> usize {
        self.containers.capacity() * std::mem::size_of::<Container>()
    }
}

/// Container đang mở trong lúc quét.
struct Frame {
    idx: usize,
    commas: u64,
    nonempty: bool,
}

/// Báo tiến độ và kiểm tra huỷ theo chu kỳ byte.
struct Ticker<'a> {
    next: usize,
    interval: usize,
    progress: &'a dyn Fn(u64),
    cancel: &'a AtomicBool,
}

impl<'a> Ticker<'a> {
    fn new(start: usize, interval: u64, progress: &'a dyn Fn(u64), cancel: &'a AtomicBool) -> Self {
        let interval = usize::try_from(interval.max(1)).unwrap_or(usize::MAX);
        Self {
            next: start.saturating_add(interval),
            interval,
            progress,
            cancel,
        }
    }

    #[inline]
    fn tick(&mut self, pos: usize) -> Result<()> {
        if pos < self.next {
            return Ok(());
        }
        self.next = pos.saturating_add(self.interval);
        (self.progress)(pos as u64);
        if self.cancel.load(Ordering::Relaxed) {
            return Err(JvError::Cancelled);
        }
        Ok(())
    }
}

/// Bảng tra: `true` với byte mang cấu trúc (`"` `{` `[` `}` `]` `,`).
static STRUCTURAL: [bool; 256] = {
    let mut t = [false; 256];
    t[b'"' as usize] = true;
    t[b'{' as usize] = true;
    t[b'[' as usize] = true;
    t[b'}' as usize] = true;
    t[b']' as usize] = true;
    t[b',' as usize] = true;
    t
};

/// Vòng lặp nóng: quét từ container gốc tại `root`, trả offset sau dấu đóng gốc.
///
/// Tiến độ/huỷ được kiểm tra theo khối `progress_interval` byte (ngoài vòng
/// lặp trong) để vòng lặp trong chỉ còn một phép tra bảng cho mỗi byte.
fn scan_containers(
    b: &[u8],
    root: usize,
    out: &mut Vec<Container>,
    mut ticker: Ticker<'_>,
) -> Result<usize> {
    let mut stack: Vec<Frame> = Vec::new();
    let mut i = root;
    while i < b.len() {
        ticker.tick(i)?;
        let limit = ticker.next.min(b.len());
        while i < limit {
            let c = b[i];
            if !STRUCTURAL[c as usize] {
                i += 1;
                continue;
            }
            match c {
                b'"' => {
                    i = string_end(b, i)?;
                    continue;
                }
                b'{' | b'[' => stack.push(open_container(b, i, c, out)),
                b'}' | b']' => {
                    close_container(i, c, &mut stack, out)?;
                    if stack.is_empty() {
                        return Ok(i + 1);
                    }
                }
                _ => {
                    if let Some(top) = stack.last_mut() {
                        top.commas += 1;
                    }
                }
            }
            i += 1;
        }
    }
    let offset = stack.last().map_or(root as u64, |f| out[f.idx].start);
    Err(JvError::Unclosed { offset })
}

/// Ghi container mới. Container rỗng ⇔ byte không-whitespace kế tiếp là dấu đóng
/// (tính một lần ở đây thay vì đánh dấu ở mỗi byte trong vòng lặp nóng).
fn open_container(b: &[u8], i: usize, c: u8, out: &mut Vec<Container>) -> Frame {
    let kind = if c == b'{' {
        ContainerKind::Object
    } else {
        ContainerKind::Array
    };
    out.push(Container {
        start: i as u64,
        end: 0,
        child_count: 0,
        kind,
    });
    let next = b.get(skip_ws(b, i + 1));
    Frame {
        idx: out.len() - 1,
        commas: 0,
        nonempty: !matches!(next, None | Some(b'}' | b']')),
    }
}

fn close_container(i: usize, c: u8, stack: &mut Vec<Frame>, out: &mut [Container]) -> Result<()> {
    let offset = i as u64;
    let frame = stack.pop().ok_or(JvError::UnexpectedClose { offset })?;
    let container = &mut out[frame.idx];
    let expected = match container.kind {
        ContainerKind::Object => b'}',
        ContainerKind::Array => b']',
    };
    if c != expected {
        return Err(JvError::MismatchedBracket { offset });
    }
    container.end = offset + 1;
    container.child_count = if frame.nonempty { frame.commas + 1 } else { 0 };
    Ok(())
}

/// Sau giá trị gốc chỉ được phép có whitespace.
/// Dấu đóng thừa → `UnexpectedClose`, byte khác → `TrailingData`.
fn check_trailing(b: &[u8], end: usize) -> Result<()> {
    let pos = skip_ws(b, end);
    match b.get(pos) {
        None => Ok(()),
        Some(b'}' | b']') => Err(JvError::UnexpectedClose { offset: pos as u64 }),
        Some(_) => Err(JvError::TrailingData { offset: pos as u64 }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build(s: &[u8]) -> Result<StructuralIndex> {
        StructuralIndex::build(s, &|_| {}, &AtomicBool::new(false))
    }

    fn ok(s: &str) -> StructuralIndex {
        build(s.as_bytes()).unwrap_or_else(|e| panic!("{s}: {e}"))
    }

    /// (start, end, child_count) của mọi container.
    fn shape(s: &str) -> Vec<(u64, u64, u64)> {
        ok(s)
            .containers()
            .iter()
            .map(|c| (c.start, c.end, c.child_count))
            .collect()
    }

    fn err_offset(s: &[u8]) -> (JvError, Option<u64>) {
        let e = build(s).expect_err("phải lỗi");
        let off = e.offset();
        (e, off)
    }

    #[test]
    fn container_is_32_bytes() {
        assert_eq!(std::mem::size_of::<Container>(), 32);
    }

    #[test]
    fn simple_shapes() {
        assert_eq!(shape("{}"), vec![(0, 2, 0)]);
        assert_eq!(shape("[ ]"), vec![(0, 3, 0)]);
        assert_eq!(shape("[1]"), vec![(0, 3, 1)]);
        assert_eq!(shape("[1,2,3]"), vec![(0, 7, 3)]);
        assert_eq!(shape(r#"{"a":1,"b":[]}"#), vec![(0, 14, 2), (11, 13, 0)]);
        assert_eq!(
            shape("[[],{},[[1]]]"),
            vec![(0, 13, 3), (1, 3, 0), (4, 6, 0), (7, 12, 1), (8, 11, 1)]
        );
        assert_eq!(shape(" \n[\n]\n "), vec![(2, 5, 0)]);
    }

    #[test]
    fn single_empty_string_child_is_counted() {
        assert_eq!(shape(r#"[""]"#), vec![(0, 4, 1)]);
        assert_eq!(shape(r#"{"":""}"#), vec![(0, 7, 1)]);
    }

    #[test]
    fn strings_with_structural_chars_do_not_shift_structure() {
        let s = r#"{"k{":"]},[\"","\\":"\\\"",",":[",]"]}"#;
        let idx = ok(s);
        assert_eq!(idx.container_count(), 2);
        assert_eq!(idx.containers()[0].child_count, 3);
        assert_eq!(idx.containers()[1].child_count, 1);
        assert_eq!(idx.containers()[0].end, s.len() as u64);
    }

    #[test]
    fn root_value_kinds() {
        let cases = [
            ("{}", ValueKind::Object, 0, 2),
            ("  []  ", ValueKind::Array, 2, 4),
            (r#""abc""#, ValueKind::String, 0, 5),
            (" 42\n", ValueKind::Number, 1, 3),
            ("true", ValueKind::Bool, 0, 4),
            ("null", ValueKind::Null, 0, 4),
        ];
        for (s, kind, start, end) in cases {
            let root = ok(s).root();
            assert_eq!(root.kind, kind, "{s}");
            assert_eq!(root.span, Span { start, end }, "{s}");
        }
        assert_eq!(ok("42").container_count(), 0);
    }

    #[test]
    fn container_at_uses_start_offset() {
        let idx = ok(r#"{"a":[1,{"b":2}]}"#);
        assert_eq!(
            idx.container_at(5).map(|c| c.kind),
            Some(ContainerKind::Array)
        );
        assert_eq!(idx.container_at(8).map(|c| c.child_count), Some(1));
        assert!(idx.container_at(1).is_none());
    }

    #[test]
    fn whitespace_only_has_no_root() {
        for s in ["", " ", "\n\t\r "] {
            assert!(
                matches!(build(s.as_bytes()), Err(JvError::NoRootValue)),
                "{s:?}"
            );
        }
    }

    #[test]
    fn bracket_errors_report_exact_offset() {
        let cases: &[(&[u8], u64)] = &[
            (b"[1,2}", 4),      // MismatchedBracket
            (b"{\"a\":[}", 6),  // MismatchedBracket
            (b"]", 0),          // UnexpectedClose ở gốc
            (b"[1]]", 3),       // UnexpectedClose sau gốc
            (b"[[1]", 0),       // Unclosed: container trong cùng chưa đóng
            (b"{\"a\":[1,", 5), // Unclosed: mảng tại 5
        ];
        for &(s, off) in cases {
            let (e, got) = err_offset(s);
            assert_eq!(got, Some(off), "{:?}: {e}", String::from_utf8_lossy(s));
        }
        assert!(matches!(
            build(b"[1,2}"),
            Err(JvError::MismatchedBracket { .. })
        ));
        assert!(matches!(
            build(b"[1]]"),
            Err(JvError::UnexpectedClose { .. })
        ));
        assert!(matches!(build(b"[[1]"), Err(JvError::Unclosed { .. })));
    }

    #[test]
    fn truncated_inside_string() {
        let (e, off) = err_offset(br#"{"a":"abc"#);
        assert!(matches!(e, JvError::UnterminatedString { .. }), "{e}");
        assert_eq!(off, Some(5));
        let (e, _) = err_offset(br#""abc\""#);
        assert!(
            matches!(e, JvError::UnterminatedString { offset: 0 }),
            "{e}"
        );
    }

    #[test]
    fn trailing_data_after_root() {
        let cases: &[(&[u8], u64)] =
            &[(b"{} x", 3), (b"1 2", 2), (br#""a""b""#, 3), (b"[]\n{}", 3)];
        for &(s, off) in cases {
            match build(s) {
                Err(JvError::TrailingData { offset }) => assert_eq!(offset, off),
                other => panic!("{:?}: {other:?}", String::from_utf8_lossy(s)),
            }
        }
    }

    #[test]
    fn invalid_root_byte_is_syntax_error() {
        assert!(matches!(
            build(b"  x"),
            Err(JvError::Syntax { offset: 2, .. })
        ));
    }

    #[test]
    fn invalid_utf8_does_not_panic() {
        let idx = build(b"[\"\xff\xfe\", \x80]").expect("không validate UTF-8");
        assert_eq!(idx.containers()[0].child_count, 2);
    }

    #[test]
    fn deep_nesting_100k_without_stack_overflow() {
        const DEPTH: usize = 100_000;
        let mut s = "[".repeat(DEPTH);
        s.push('1');
        s.push_str(&"]".repeat(DEPTH));
        let idx = ok(&s);
        assert_eq!(idx.container_count(), DEPTH);
        let inner = idx.containers()[DEPTH - 1];
        assert_eq!(
            (inner.start, inner.end, inner.child_count),
            ((DEPTH - 1) as u64, (DEPTH + 2) as u64, 1)
        );
    }

    #[test]
    fn progress_and_cancel() {
        let data = format!("[{}0]", "0,".repeat(1000));
        let cfg = Config {
            progress_interval: 100,
            ..Config::default()
        };
        let calls = std::cell::Cell::new(0u32);
        let last = std::cell::Cell::new(0u64);
        let progress = |p: u64| {
            calls.set(calls.get() + 1);
            last.set(p);
        };
        StructuralIndex::build_with_config(
            data.as_bytes(),
            &cfg,
            &progress,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert!(calls.get() >= 20, "calls = {}", calls.get());
        assert_eq!(last.get(), data.len() as u64);

        let cancelled = StructuralIndex::build_with_config(
            data.as_bytes(),
            &cfg,
            &|_| {},
            &AtomicBool::new(true),
        );
        assert!(matches!(cancelled, Err(JvError::Cancelled)));
    }

    #[test]
    fn span_helpers() {
        let s = Span { start: 3, end: 7 };
        assert_eq!(s.len(), 4);
        assert!(s.contains(3) && s.contains(6) && !s.contains(7));
        assert!(Span { start: 2, end: 2 }.is_empty());
    }
}
