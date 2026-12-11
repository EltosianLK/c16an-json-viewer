//! Đổi offset byte của lỗi thành vị trí dễ đọc: dòng, cột và đoạn trích quanh lỗi.

use memchr::{memchr, memrchr};

use crate::error::JvError;

/// Số ký tự tối đa mỗi bên vị trí lỗi trong đoạn trích.
const EXCERPT_CHARS: usize = 40;
/// Số byte tối đa đọc mỗi bên (một ký tự UTF-8 dài tối đa 4 byte).
const EXCERPT_BYTES: usize = EXCERPT_CHARS * 4;

/// Dòng và cột (đều đếm từ 1; cột tính theo ký tự, không theo byte).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Location {
    /// Số dòng.
    pub line: u64,
    /// Số cột (ký tự) trong dòng.
    pub column: u64,
}

/// Vị trí của `offset` trong `bytes`. Offset vượt cuối được coi là cuối file.
///
/// Đếm dòng bằng vòng lặp đơn giản (trình biên dịch tự vector hoá): vài GB/s,
/// chỉ chạy một lần khi có lỗi.
pub fn locate(bytes: &[u8], offset: u64) -> Location {
    let off = usize::try_from(offset).map_or(bytes.len(), |o| o.min(bytes.len()));
    let head = &bytes[..off];
    let line = head.iter().filter(|&&c| c == b'\n').count() as u64 + 1;
    let line_start = memrchr(b'\n', head).map_or(0, |i| i + 1);
    Location {
        line,
        column: char_count(&head[line_start..]) as u64 + 1,
    }
}

/// Số ký tự UTF-8 (đếm các byte không phải byte tiếp nối).
fn char_count(s: &[u8]) -> usize {
    s.iter().filter(|&&c| c & 0xC0 != 0x80).count()
}

/// Lỗi dữ liệu kèm vị trí và đoạn trích để hiển thị cho người dùng.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    /// Thông báo lỗi.
    pub message: String,
    /// Offset byte của lỗi.
    pub offset: u64,
    /// Dòng / cột của lỗi.
    pub location: Location,
    /// Đoạn văn bản quanh lỗi trên cùng một dòng (ký tự điều khiển đổi thành dấu cách).
    pub excerpt: String,
    /// Vị trí (theo ký tự) của lỗi trong `excerpt`.
    pub caret: usize,
}

impl Diagnostic {
    /// Tạo từ lỗi có offset; `None` nếu lỗi không gắn với dữ liệu (I/O, huỷ…).
    pub fn new(err: &JvError, bytes: &[u8]) -> Option<Self> {
        let offset = err.offset()?;
        let (excerpt, caret) = excerpt(bytes, offset);
        Some(Self {
            message: err.to_string(),
            offset,
            location: locate(bytes, offset),
            excerpt,
            caret,
        })
    }

    /// Dòng đặt dưới `excerpt`, có `^` chỉ đúng vị trí lỗi.
    pub fn caret_line(&self) -> String {
        format!("{}^", " ".repeat(self.caret))
    }

    /// "dòng L, cột C (offset O)".
    pub fn position(&self) -> String {
        crate::tr!(
            "dòng {0}, cột {1} (offset {2})",
            self.location.line,
            self.location.column,
            self.offset
        )
    }
}

/// Đoạn trích quanh `offset` trong dòng chứa nó, và vị trí lỗi trong đoạn trích.
fn excerpt(bytes: &[u8], offset: u64) -> (String, usize) {
    let off = usize::try_from(offset).map_or(bytes.len(), |o| o.min(bytes.len()));
    let line_start = memrchr(b'\n', &bytes[..off]).map_or(0, |i| i + 1);
    let line_end = memchr(b'\n', &bytes[off..]).map_or(bytes.len(), |i| off + i);
    let lo = line_start.max(off.saturating_sub(EXCERPT_BYTES));
    let hi = line_end.min(off.saturating_add(EXCERPT_BYTES));
    let before: Vec<char> = printable(&bytes[lo..off]);
    let before = &before[before.len().saturating_sub(EXCERPT_CHARS)..];
    let after = printable(&bytes[off..hi]);
    let text: String = before
        .iter()
        .chain(after.iter().take(EXCERPT_CHARS))
        .collect();
    (text, before.len())
}

/// Ký tự hiển thị được (UTF-8 sai → `�`, ký tự điều khiển → dấu cách).
fn printable(s: &[u8]) -> Vec<char> {
    String::from_utf8_lossy(s)
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locate_counts_lines_and_chars() {
        let s = "{\n  \"tên\": x\n}".as_bytes();
        let x = s.iter().position(|&c| c == b'x').unwrap() as u64;
        assert_eq!(
            locate(s, x),
            Location {
                line: 2,
                column: 10
            }
        );
        assert_eq!(locate(s, 0), Location { line: 1, column: 1 });
        assert_eq!(locate(s, 999).line, 3);
    }

    #[test]
    fn diagnostic_points_caret_at_error() {
        let s = br#"{"a": [1,,2]}"#;
        let err = JvError::Invalid {
            offset: 9,
            reason: "thử",
        };
        let d = Diagnostic::new(&err, s).unwrap();
        assert_eq!(d.excerpt, r#"{"a": [1,,2]}"#);
        assert_eq!(d.caret, 9);
        assert_eq!(d.caret_line(), "         ^");
        assert_eq!(d.position(), "dòng 1, cột 10 (offset 9)");
        assert!(Diagnostic::new(&JvError::Cancelled, s).is_none());
    }

    #[test]
    fn excerpt_is_clipped_to_its_line_and_width() {
        let long = format!("[{}x{}]", "1,".repeat(100), ",2".repeat(100));
        let off = long.find('x').unwrap() as u64;
        let (text, caret) = excerpt(long.as_bytes(), off);
        assert_eq!(caret, EXCERPT_CHARS);
        assert_eq!(text.chars().nth(caret), Some('x'));
        assert_eq!(text.chars().count(), 2 * EXCERPT_CHARS);
        let (text, caret) = excerpt(b"[1,\n\t2 x\n]", 7);
        assert_eq!((text.as_str(), caret), (" 2 x", 3));
    }
}
