//! Đường dẫn kiểu JSONPath rút gọn: `$`, `.key`, `['k\'ey']`, `[12]`.
//!
//! - [`format_path`] sinh đường dẫn chuẩn (quy tắc spec mục 5.6).
//! - [`parse_path`] đọc lại đường dẫn đó (thêm `["k"]` cho tiện gõ tay).
//! - [`resolve`] tìm giá trị theo đường dẫn bằng [`Navigator`].

use crate::error::{JvError, Result};
use crate::index::{ContainerKind, Span};
use crate::navigator::{ChildEntry, Navigator};

/// Một đoạn đường dẫn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Segment {
    /// Key của object (đã decode escape JSON).
    Key(String),
    /// Chỉ số phần tử mảng.
    Index(u64),
}

/// Sinh đường dẫn: key là định danh `[A-Za-z_][A-Za-z0-9_]*` → `.key`,
/// ngược lại → `['k\'ey']` (escape `'` và `\`); phần tử mảng → `[12]`.
pub fn format_path(segments: &[Segment]) -> String {
    let mut out = String::from("$");
    for seg in segments {
        match seg {
            Segment::Index(i) => out.push_str(&format!("[{i}]")),
            Segment::Key(k) if is_identifier(k) => {
                out.push('.');
                out.push_str(k);
            }
            Segment::Key(k) => {
                out.push_str("['");
                for ch in k.chars() {
                    if matches!(ch, '\'' | '\\') {
                        out.push('\\');
                    }
                    out.push(ch);
                }
                out.push_str("']");
            }
        }
    }
    out
}

fn is_identifier(k: &str) -> bool {
    let mut chars = k.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Phân tích đường dẫn do [`format_path`] sinh ra (chấp nhận thêm `["k"]`).
pub fn parse_path(path: &str) -> Result<Vec<Segment>> {
    let mut p = PathParser { s: path, pos: 0 };
    p.consume('$', "đường dẫn phải bắt đầu bằng '$'")?;
    let mut segments = Vec::new();
    while let Some(c) = p.peek() {
        let seg = match c {
            '.' => {
                p.pos += 1;
                p.dotted_key()?
            }
            '[' => {
                p.pos += 1;
                p.bracketed()?
            }
            _ => return Err(p.error("cần '.' hoặc '['")),
        };
        segments.push(seg);
    }
    Ok(segments)
}

struct PathParser<'s> {
    s: &'s str,
    pos: usize,
}

impl PathParser<'_> {
    fn peek(&self) -> Option<char> {
        self.s[self.pos..].chars().next()
    }

    fn error(&self, reason: &'static str) -> JvError {
        JvError::InvalidPath {
            position: self.pos,
            reason,
        }
    }

    fn consume(&mut self, c: char, reason: &'static str) -> Result<()> {
        if self.peek() != Some(c) {
            return Err(self.error(reason));
        }
        self.pos += c.len_utf8();
        Ok(())
    }

    /// `.key` — đọc tới `.` hoặc `[` kế tiếp.
    fn dotted_key(&mut self) -> Result<Segment> {
        let rest = &self.s[self.pos..];
        let len = rest.find(['.', '[']).unwrap_or(rest.len());
        if len == 0 {
            return Err(self.error("key rỗng sau '.'"));
        }
        self.pos += len;
        Ok(Segment::Key(rest[..len].to_string()))
    }

    /// `[123]`, `['key']` hoặc `["key"]` (sau dấu `[`).
    fn bracketed(&mut self) -> Result<Segment> {
        let seg = match self.peek() {
            Some(q @ ('\'' | '"')) => {
                self.pos += 1;
                Segment::Key(self.quoted(q)?)
            }
            _ => {
                let rest = &self.s[self.pos..];
                let len = rest
                    .find(|c: char| !c.is_ascii_digit())
                    .unwrap_or(rest.len());
                let n = rest[..len]
                    .parse()
                    .map_err(|_| self.error("cần số nguyên không âm hoặc key trong nháy"))?;
                self.pos += len;
                Segment::Index(n)
            }
        };
        self.consume(']', "thiếu ']'")?;
        Ok(seg)
    }

    /// Chuỗi trong nháy `q`, `\x` → `x`.
    fn quoted(&mut self, q: char) -> Result<String> {
        let mut out = String::new();
        let mut chars = self.s[self.pos..].char_indices();
        while let Some((i, c)) = chars.next() {
            match c {
                '\\' => match chars.next() {
                    Some((_, esc)) => out.push(esc),
                    None => break,
                },
                c if c == q => {
                    self.pos += i + 1;
                    return Ok(out);
                }
                c => out.push(c),
            }
        }
        self.pos = self.s.len();
        Err(self.error("thiếu dấu nháy đóng"))
    }
}

/// Decode span key/chuỗi JSON (gồm dấu `"`) thành `String`.
///
/// Escape sai hoặc UTF-8 không hợp lệ → hiển thị lossy phần bên trong, không panic.
pub fn decode_string(bytes: &[u8], span: Span) -> String {
    let raw = &bytes[span.start as usize..span.end as usize];
    serde_json::from_slice::<String>(raw).unwrap_or_else(|_| {
        let inner = raw.get(1..raw.len().saturating_sub(1)).unwrap_or_default();
        String::from_utf8_lossy(inner).into_owned()
    })
}

/// So khớp key mà không cấp phát khi key thô không chứa escape.
fn key_matches(bytes: &[u8], key: Span, wanted: &str) -> bool {
    let raw = &bytes[key.start as usize..key.end as usize];
    let inner = raw.get(1..raw.len().saturating_sub(1)).unwrap_or_default();
    if !inner.contains(&b'\\') {
        return inner == wanted.as_bytes();
    }
    decode_string(bytes, key) == wanted
}

/// Tìm giá trị theo đường dẫn. Key trùng lặp → lấy key **đầu tiên**.
pub fn resolve(nav: &Navigator, segments: &[Segment]) -> Result<ChildEntry> {
    let mut entry = nav.root_entry();
    for (depth, seg) in segments.iter().enumerate() {
        let not_found = || JvError::PathNotFound {
            path: format_path(&segments[..=depth]),
        };
        let c = *nav.container_of(&entry).ok_or_else(not_found)?;
        let found = match (seg, c.kind) {
            (Segment::Index(n), ContainerKind::Array) => nav.nth_child(&c, *n)?,
            (Segment::Key(k), ContainerKind::Object) => find_key(nav, &c, k)?,
            _ => None,
        };
        entry = found.ok_or_else(not_found)?;
    }
    Ok(entry)
}

fn find_key(
    nav: &Navigator,
    c: &crate::index::Container,
    wanted: &str,
) -> Result<Option<ChildEntry>> {
    for child in nav.children(c) {
        let child = child?;
        if child
            .key
            .is_some_and(|k| key_matches(nav.bytes(), k, wanted))
        {
            return Ok(Some(child));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::StructuralIndex;
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;

    fn key(k: &str) -> Segment {
        Segment::Key(k.into())
    }

    #[test]
    fn format_rules() {
        assert_eq!(format_path(&[]), "$");
        assert_eq!(
            format_path(&[key("data"), Segment::Index(42)]),
            "$.data[42]"
        );
        assert_eq!(format_path(&[key("_a1"), key("B_2")]), "$._a1.B_2");
        assert_eq!(format_path(&[key("x y")]), "$['x y']");
        assert_eq!(format_path(&[key("1a")]), "$['1a']");
        assert_eq!(format_path(&[key("")]), "$['']");
        assert_eq!(format_path(&[key(r"k'e\y")]), r"$['k\'e\\y']");
        assert_eq!(format_path(&[key("Tên")]), "$['Tên']");
    }

    #[test]
    fn parse_examples() {
        assert_eq!(parse_path("$").unwrap(), vec![]);
        assert_eq!(
            parse_path("$.a.b[3]['x y'][\"z\"]").unwrap(),
            vec![key("a"), key("b"), Segment::Index(3), key("x y"), key("z")]
        );
        assert_eq!(parse_path(r"$['k\'e\\y']").unwrap(), vec![key(r"k'e\y")]);
        assert_eq!(
            parse_path("$.Tên[0]").unwrap(),
            vec![key("Tên"), Segment::Index(0)]
        );
    }

    #[test]
    fn parse_errors_have_position() {
        let cases = [
            ("a", 0),
            ("$x", 1),
            ("$.", 2),
            ("$[", 2),
            ("$[1", 3),
            ("$['a", 4),
            ("$[-1]", 2),
            ("$.a[b]", 4),
        ];
        for (s, pos) in cases {
            match parse_path(s) {
                Err(JvError::InvalidPath { position, .. }) => assert_eq!(position, pos, "{s}"),
                other => panic!("{s}: {other:?}"),
            }
        }
    }

    #[test]
    fn format_then_parse_round_trips() {
        let segs = vec![
            key("a"),
            key("x y"),
            key(r"'\"),
            key(""),
            Segment::Index(7),
            key("Việt"),
        ];
        assert_eq!(parse_path(&format_path(&segs)).unwrap(), segs);
    }

    fn nav(s: &str) -> Navigator {
        let bytes = s.as_bytes().to_vec();
        let index = StructuralIndex::build(&bytes, &|_| {}, &AtomicBool::new(false)).unwrap();
        Navigator::new(Arc::new(bytes), Arc::new(index), 2)
    }

    fn get(n: &Navigator, path: &str) -> Result<String> {
        let e = resolve(n, &parse_path(path)?)?;
        Ok(
            String::from_utf8_lossy(&n.bytes()[e.value.start as usize..e.value.end as usize])
                .into_owned(),
        )
    }

    #[test]
    fn resolve_values() {
        let n = nav(r#"{"a":{"b":[10,11,12,{"x y":"ok"}]},"k\"q":1,"Tên":"Việt","dup":1,"dup":2}"#);
        assert_eq!(get(&n, "$.a.b[3]['x y']").unwrap(), r#""ok""#);
        assert_eq!(get(&n, "$.a.b[2]").unwrap(), "12");
        assert_eq!(get(&n, "$['k\"q']").unwrap(), "1");
        assert_eq!(get(&n, "$['Tên']").unwrap(), r#""Việt""#);
        assert_eq!(get(&n, "$.dup").unwrap(), "1");
        assert!(get(&n, "$").unwrap().starts_with("{\"a\""));
    }

    #[test]
    fn resolve_not_found_reports_prefix() {
        let n = nav(r#"{"a":[1,2]}"#);
        let cases = [
            ("$.b", "$.b"),
            ("$.a[2]", "$.a[2]"),
            ("$.a.x", "$.a.x"),
            ("$.a[0][0]", "$.a[0][0]"),
            ("$[0]", "$[0]"),
        ];
        for (path, prefix) in cases {
            match get(&n, path) {
                Err(JvError::PathNotFound { path: p }) => assert_eq!(p, prefix),
                other => panic!("{path}: {other:?}"),
            }
        }
    }

    #[test]
    fn decode_string_is_lossy_on_bad_input() {
        let b = b"\"a\\u00e9\" \"\xff\" \"\\x\"";
        assert_eq!(decode_string(b, Span { start: 0, end: 9 }), "a\u{e9}");
        assert_eq!(decode_string(b, Span { start: 10, end: 13 }), "\u{fffd}");
        assert_eq!(decode_string(b, Span { start: 14, end: 18 }), "\\x");
    }
}
