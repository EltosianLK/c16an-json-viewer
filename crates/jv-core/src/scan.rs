//! Hàm quét byte cấp thấp: thuần, không cấp phát, không đệ quy.

use memchr::memchr2;

use crate::error::{JvError, Result};

/// Loại giá trị JSON, xác định từ byte đầu tiên.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ValueKind {
    /// `{ … }`
    Object,
    /// `[ … ]`
    Array,
    /// `"…"`
    String,
    /// `-12.5e3`
    Number,
    /// `true` / `false`
    Bool,
    /// `null`
    Null,
}

/// `true` nếu `c` là whitespace JSON (space, tab, LF, CR).
#[inline]
pub fn is_ws(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\r')
}

/// Trả vị trí byte không phải whitespace đầu tiên tính từ `pos`
/// (hoặc `b.len()` nếu hết dữ liệu).
#[inline]
pub fn skip_ws(b: &[u8], pos: usize) -> usize {
    let tail = b.get(pos..).unwrap_or_default();
    pos + tail.iter().take_while(|&&c| is_ws(c)).count()
}

/// Số byte đầu của chuỗi được quét tuần tự trước khi chuyển sang `memchr2`
/// (chuỗi JSON thường rất ngắn, chi phí khởi tạo `memchr2` khi đó trội hơn).
const SHORT_STRING_SCAN: usize = 16;

/// Cho `open_quote` là vị trí dấu `"` mở, trả vị trí **sau** dấu `"` đóng.
///
/// Dùng `memchr2` tìm `"`/`\`; gặp `\` thì nhảy 2 byte. Không validate UTF-8
/// hay tính hợp lệ của escape. Hết dữ liệu trước dấu đóng →
/// [`JvError::UnterminatedString`] với offset của dấu mở.
#[inline]
pub fn string_end(b: &[u8], open_quote: usize) -> Result<usize> {
    let mut i = open_quote + 1;
    let fast_end = b.len().min(i + SHORT_STRING_SCAN);
    while i < fast_end {
        match b[i] {
            b'"' => return Ok(i + 1),
            b'\\' => i += 2,
            _ => i += 1,
        }
    }
    string_end_slow(b, open_quote, i)
}

/// Phần còn lại của [`string_end`], bắt đầu từ `i`, dùng `memchr2`.
fn string_end_slow(b: &[u8], open_quote: usize, mut i: usize) -> Result<usize> {
    let unterminated = || JvError::UnterminatedString {
        offset: open_quote as u64,
    };
    while i < b.len() {
        let hit = i + memchr2(b'"', b'\\', &b[i..]).ok_or_else(unterminated)?;
        if b[hit] == b'"' {
            return Ok(hit + 1);
        }
        i = hit + 2; // bỏ qua `\` và ký tự được escape
    }
    Err(unterminated())
}

/// Trả vị trí kết thúc (exclusive) của giá trị vô hướng (số, `true`,
/// `false`, `null`) bắt đầu tại `pos`: dừng ở `,` `}` `]` `:` hoặc whitespace.
#[inline]
pub fn scalar_end(b: &[u8], pos: usize) -> usize {
    let tail = b.get(pos..).unwrap_or_default();
    pos + tail
        .iter()
        .take_while(|&&c| !is_ws(c) && !matches!(c, b',' | b'}' | b']' | b':'))
        .count()
}

/// Suy ra [`ValueKind`] từ byte đầu của giá trị; `None` nếu không hợp lệ.
#[inline]
pub fn value_kind(first_byte: u8) -> Option<ValueKind> {
    match first_byte {
        b'{' => Some(ValueKind::Object),
        b'[' => Some(ValueKind::Array),
        b'"' => Some(ValueKind::String),
        b'-' | b'0'..=b'9' => Some(ValueKind::Number),
        b't' | b'f' => Some(ValueKind::Bool),
        b'n' => Some(ValueKind::Null),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ---- skip_ws ----

    #[test]
    fn skip_ws_cases() {
        let cases: &[(&[u8], usize, usize)] = &[
            (b"", 0, 0),
            (b"abc", 0, 0),
            (b" \t\r\nx", 0, 4),
            (b"x   ", 1, 4),      // tới cuối
            (b"  ", 5, 5),        // pos vượt quá độ dài: không panic
            (b"\x0b x", 0, 0),    // \v không phải whitespace JSON
            (b"\xc2\xa0x", 0, 0), // NBSP không phải whitespace JSON
        ];
        for &(input, pos, want) in cases {
            assert_eq!(skip_ws(input, pos), want, "input={input:?} pos={pos}");
        }
    }

    // ---- string_end ----

    fn end_ok(s: &[u8]) -> usize {
        string_end(s, 0).unwrap_or_else(|e| panic!("{s:?}: {e}"))
    }

    #[test]
    fn string_end_simple_and_escapes() {
        let cases: &[(&[u8], usize)] = &[
            (br#""""#, 2),
            (br#""abc""#, 5),
            (br#""a\"b""#, 6), // \" không đóng chuỗi
            (br#""a\\""#, 5),  // \\ rồi " đóng
            (br#""\\\"""#, 6), // \\ \" rồi " đóng
            (br#""\\\\""#, 6),
            (br#""{]},:""#, 7), // ký tự cấu trúc trong chuỗi
            ("\"Tiếng Việt\"".as_bytes(), "\"Tiếng Việt\"".len()),
        ];
        for &(input, want) in cases {
            assert_eq!(
                end_ok(input),
                want,
                "input={:?}",
                String::from_utf8_lossy(input)
            );
        }
    }

    #[test]
    fn string_end_stops_at_first_closing_quote() {
        let b = br#"{"k":"v","x":1}"#;
        assert_eq!(string_end(b, 1).unwrap(), 4); // "k"
        assert_eq!(string_end(b, 5).unwrap(), 8); // "v"
    }

    #[test]
    fn string_end_unterminated_reports_open_offset() {
        let cases: &[(&[u8], usize)] = &[
            (b"\"", 0),
            (b"\"abc", 0),
            (br#"  "a\""#, 2), // \" ở cuối không đóng
            (br#""a\"#, 0),    // `\` là byte cuối cùng
            (br#"x"\\\"#, 1),
        ];
        for &(input, open) in cases {
            match string_end(input, open) {
                Err(JvError::UnterminatedString { offset }) => assert_eq!(offset, open as u64),
                other => panic!("{input:?}: {other:?}"),
            }
        }
    }

    #[test]
    fn string_end_invalid_utf8_does_not_panic() {
        assert_eq!(end_ok(b"\"\xff\xfe\x80\""), 5);
    }

    #[test]
    fn string_end_long_string() {
        let mut s = vec![b'"'];
        s.extend(std::iter::repeat_n(b'a', 1 << 20));
        s.extend_from_slice(br#"\"\\"#);
        s.push(b'"');
        assert_eq!(end_ok(&s), s.len());
    }

    // ---- scalar_end ----

    #[test]
    fn scalar_end_cases() {
        let cases: &[(&[u8], usize, usize)] = &[
            (b"123", 0, 3),
            (b"-1.5e+10,", 0, 8),
            (b"true}", 0, 4),
            (b"false]", 0, 5),
            (b"null ", 0, 4),
            (b"42\n", 0, 2),
            (b"[1,22,3]", 3, 5),
            (b"7:", 0, 1),
            (b"", 0, 0),
            (b"1", 9, 9), // pos vượt quá độ dài: không panic
        ];
        for &(input, pos, want) in cases {
            assert_eq!(scalar_end(input, pos), want, "input={input:?} pos={pos}");
        }
    }

    // ---- value_kind ----

    #[test]
    fn value_kind_cases() {
        use ValueKind::*;
        let cases = [
            (b'{', Some(Object)),
            (b'[', Some(Array)),
            (b'"', Some(String)),
            (b'-', Some(Number)),
            (b'0', Some(Number)),
            (b'9', Some(Number)),
            (b't', Some(Bool)),
            (b'f', Some(Bool)),
            (b'n', Some(Null)),
            (b'}', None),
            (b',', None),
            (b'x', None),
            (b' ', None),
        ];
        for (c, want) in cases {
            assert_eq!(value_kind(c), want, "byte={:?}", c as char);
        }
    }
}
