//! Kiểm tra chặt chẽ từng token JSON (RFC 8259): chuỗi, số, `true`/`false`/`null`.
//!
//! Mỗi hàm nhận vị trí byte đầu của token, trả vị trí ngay sau token hoặc lỗi
//! [`JvError::Invalid`] kèm offset chính xác của byte sai.

use crate::error::{JvError, Result};

/// Thông báo cho literal sai (`tru`, `nul`, `True`, `NaN`…).
const BAD_LITERAL: &str =
    "giá trị không hợp lệ (chỉ chấp nhận true, false, null; NaN/Infinity/undefined không phải JSON)";

/// Lỗi ngữ pháp tại `offset`.
pub(crate) fn invalid(offset: usize, reason: &'static str) -> JvError {
    JvError::Invalid {
        offset: offset as u64,
        reason,
    }
}

/// Chuỗi bắt đầu bằng `"` tại `pos`: kiểm tra ký tự điều khiển, escape, UTF-8 trong
/// **một lượt**. Đường nhanh: xét 8 byte một lần, khối toàn ASCII thường (không `"`,
/// `\\`, ký tự điều khiển) được bỏ qua ngay. Chỉ kiểm tra UTF-8 khi có byte ≥ 0x80.
pub(crate) fn string(b: &[u8], pos: usize) -> Result<usize> {
    let unterminated = || JvError::UnterminatedString { offset: pos as u64 };
    let mut i = pos + 1;
    let mut non_ascii = false;
    loop {
        if let Some(chunk) = b.get(i..i + 8) {
            let mut word = [0u8; 8];
            word.copy_from_slice(chunk);
            let word = u64::from_le_bytes(word);
            if !needs_attention(word) {
                non_ascii |= word & HIGH != 0;
                i += 8;
                continue;
            }
        }
        match b.get(i) {
            None => return Err(unterminated()),
            Some(b'"') => break,
            Some(0x00..=0x1f) => {
                return Err(invalid(
                    i,
                    "ký tự điều khiển (xuống dòng, tab…) trong chuỗi phải được escape",
                ))
            }
            Some(b'\\') if i + 1 >= b.len() => return Err(unterminated()),
            Some(b'\\') => i = escape_end(b, i)?,
            Some(&c) => {
                non_ascii |= c >= 0x80;
                i += 1;
            }
        }
    }
    if non_ascii {
        let body = &b[pos + 1..i];
        std::str::from_utf8(body).map_err(|e| {
            invalid(
                pos + 1 + e.valid_up_to(),
                "chuỗi chứa byte UTF-8 không hợp lệ",
            )
        })?;
    }
    Ok(i + 1)
}

const ONES: u64 = 0x0101_0101_0101_0101;
const HIGH: u64 = 0x8080_8080_8080_8080;

/// `true` nếu trong 8 byte có `"`, `\\` hoặc byte < 0x20 (kỹ thuật SWAR). Byte ≥ 0x80
/// (UTF-8 nhiều byte, ví dụ chữ có dấu) không cần xét riêng: cả chuỗi được kiểm tra UTF-8
/// một lần ở cuối.
#[inline]
fn needs_attention(w: u64) -> bool {
    let has_byte = |x: u64| {
        let y = w ^ (ONES * x);
        y.wrapping_sub(ONES) & !y
    };
    let control = w.wrapping_sub(ONES * 0x20) & !w;
    (control | has_byte(u64::from(b'"')) | has_byte(u64::from(b'\\'))) & HIGH != 0
}

/// `s[i]` là `\`: trả vị trí sau chuỗi escape.
fn escape_end(s: &[u8], i: usize) -> Result<usize> {
    match s.get(i + 1) {
        Some(b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't') => Ok(i + 2),
        Some(b'u') => match s.get(i + 2..i + 6) {
            Some(hex) if hex.iter().all(u8::is_ascii_hexdigit) => Ok(i + 6),
            _ => Err(invalid(
                i,
                "\\u phải theo sau bởi đúng 4 chữ số hex (ví dụ \\u00e9)",
            )),
        },
        _ => Err(invalid(
            i,
            "escape không hợp lệ (chỉ cho phép \\\" \\\\ \\/ \\b \\f \\n \\r \\t \\uXXXX)",
        )),
    }
}

/// Vị trí sau dãy chữ số bắt đầu tại `i`.
fn digits(b: &[u8], i: usize) -> usize {
    i + b
        .get(i..)
        .unwrap_or_default()
        .iter()
        .take_while(|c| c.is_ascii_digit())
        .count()
}

/// Số `-?(0|[1-9][0-9]*)(\.[0-9]+)?([eE][+-]?[0-9]+)?` bắt đầu tại `pos`.
pub(crate) fn number(b: &[u8], pos: usize) -> Result<usize> {
    let mut i = pos + usize::from(b.get(pos) == Some(&b'-'));
    match b.get(i) {
        Some(b'0') if b.get(i + 1).is_some_and(u8::is_ascii_digit) => {
            return Err(invalid(i, "số không được có chữ số 0 thừa ở đầu"))
        }
        Some(b'0') => i += 1,
        Some(b'1'..=b'9') => i = digits(b, i),
        _ => return Err(invalid(i, "số không hợp lệ: cần chữ số")),
    }
    if b.get(i) == Some(&b'.') {
        let end = digits(b, i + 1);
        if end == i + 1 {
            return Err(invalid(i, "số không hợp lệ: cần chữ số sau dấu '.'"));
        }
        i = end;
    }
    if matches!(b.get(i), Some(b'e' | b'E')) {
        let sign = i + 1 + usize::from(matches!(b.get(i + 1), Some(b'+' | b'-')));
        let end = digits(b, sign);
        if end == sign {
            return Err(invalid(i, "số mũ không hợp lệ: cần chữ số sau 'e'"));
        }
        i = end;
    }
    delimited(b, pos, i, "số không hợp lệ")
}

/// `true` / `false` / `null` tại `pos`.
pub(crate) fn literal(b: &[u8], pos: usize) -> Result<usize> {
    let rest = b.get(pos..).unwrap_or_default();
    for word in [&b"true"[..], b"false", b"null"] {
        if rest.starts_with(word) {
            return delimited(b, pos, pos + word.len(), BAD_LITERAL);
        }
    }
    Err(invalid(pos, BAD_LITERAL))
}

/// Token `[start, end)` phải được ngăn cách với phần sau (không dính chữ/số: `12ab`, `nullx`).
fn delimited(b: &[u8], start: usize, end: usize, reason: &'static str) -> Result<usize> {
    match b.get(end) {
        Some(c) if c.is_ascii_alphanumeric() || matches!(c, b'.' | b'+' | b'-' | b'_') => {
            Err(invalid(start, reason))
        }
        _ => Ok(end),
    }
}

/// Lỗi cho byte `c` tại vị trí cần một giá trị — kèm gợi ý cho lỗi hay gặp.
pub(crate) fn unexpected_value(pos: usize, c: u8) -> JvError {
    match c {
        b'/' => invalid(pos, "JSON không cho phép chú thích (comment)"),
        b'\'' => invalid(pos, "chuỗi phải dùng ngoặc kép \", không dùng nháy đơn '"),
        b'+' | b'.' => invalid(pos, "số không hợp lệ"),
        c if c.is_ascii_alphabetic() => invalid(pos, BAD_LITERAL),
        _ => JvError::Syntax {
            offset: pos as u64,
            expected: "một giá trị JSON",
        },
    }
}

/// Lỗi cho byte `c` tại vị trí cần tên khoá của object.
pub(crate) fn unexpected_key(pos: usize, c: u8) -> JvError {
    match c {
        b'}' => invalid(pos, "dấu phẩy thừa trước '}'"),
        b'\'' => invalid(
            pos,
            "tên khoá phải dùng ngoặc kép \", không dùng nháy đơn '",
        ),
        b'/' => invalid(pos, "JSON không cho phép chú thích (comment)"),
        c if c.is_ascii_alphanumeric() || c == b'_' || c == b'$' => {
            invalid(pos, "tên khoá phải nằm trong ngoặc kép \"…\"")
        }
        _ => JvError::Syntax {
            offset: pos as u64,
            expected: "tên khoá (chuỗi trong ngoặc kép)",
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn err_at(r: Result<usize>) -> u64 {
        match r {
            Err(e) => e.offset().unwrap_or(u64::MAX),
            Ok(end) => panic!("lẽ ra phải lỗi, nhận end={end}"),
        }
    }

    #[test]
    fn valid_strings() {
        for s in [
            r#""""#,
            r#""abc""#,
            r#""a\"b\\c\/d\b\f\n\r\t""#,
            r#""é😀""#,
            "\"Tiếng Việt 😀\"",
        ] {
            assert_eq!(string(s.as_bytes(), 0).unwrap(), s.len(), "{s}");
        }
    }

    #[test]
    fn invalid_strings_point_at_bad_byte() {
        let cases: &[(&[u8], u64)] = &[
            (b"\"a\nb\"", 2),
            (b"\"ab\tc\"", 3),
            (br#""a\x""#, 2),
            (br#""\u12G4""#, 1),
            (br#""\u12""#, 1),
            (b"\"ab\xffc\"", 3),
            (b"\"\xc3\"", 1), // UTF-8 bị cắt
        ];
        for &(input, want) in cases {
            assert_eq!(err_at(string(input, 0)), want, "{input:?}");
        }
    }

    #[test]
    fn swar_flags_exactly_the_special_bytes() {
        for c in 0u8..=255 {
            let word = u64::from_le_bytes([b'a', b'b', c, b'c', b'd', b'e', b'f', b'g']);
            let special = c < 0x20 || c == b'\\' || c == b'"';
            assert_eq!(needs_attention(word), special, "byte {c:#x}");
        }
    }

    #[test]
    fn long_strings_with_late_errors() {
        let mut s = vec![b'"'];
        s.extend(std::iter::repeat_n(b'x', 1000));
        s.extend_from_slice("ệ\\n".as_bytes());
        s.push(b'"');
        assert_eq!(string(&s, 0).unwrap(), s.len());
        let n = s.len();
        s[n - 2] = b'q'; // `\\q` không phải escape hợp lệ
        assert_eq!(err_at(string(&s, 0)), n as u64 - 3);
        s[n - 3] = 0x01; // ký tự điều khiển
        assert_eq!(err_at(string(&s, 0)), n as u64 - 3);
    }

    #[test]
    fn valid_numbers() {
        for s in [
            "0", "-0", "7", "-12", "3.14", "0.5", "1e9", "1E+9", "2e-3", "-1.5e10",
        ] {
            assert_eq!(number(s.as_bytes(), 0).unwrap(), s.len(), "{s}");
        }
        assert_eq!(number(b"12,", 0).unwrap(), 2);
        assert_eq!(number(b"12]", 0).unwrap(), 2);
    }

    #[test]
    fn invalid_numbers() {
        for s in [
            "01", "-", "-a", "1.", "1.e3", "1e", "1e+", "12ab", "1.2.3", "0x1F", "--1",
        ] {
            assert!(number(s.as_bytes(), 0).is_err(), "{s}");
        }
    }

    #[test]
    fn literals() {
        for s in ["true", "false", "null"] {
            assert_eq!(literal(s.as_bytes(), 0).unwrap(), s.len());
        }
        assert_eq!(literal(b"null}", 0).unwrap(), 4);
        for s in ["tru", "nul", "fals", "nullx", "truex", "nan"] {
            assert!(literal(s.as_bytes(), 0).is_err(), "{s}");
        }
    }

    #[test]
    fn hints_for_common_mistakes() {
        assert!(unexpected_value(0, b'/').to_string().contains("chú thích"));
        assert!(unexpected_value(0, b'\'').to_string().contains("ngoặc kép"));
        assert!(unexpected_key(0, b'a').to_string().contains("ngoặc kép"));
        assert!(unexpected_key(0, b'}')
            .to_string()
            .contains("dấu phẩy thừa"));
    }
}
