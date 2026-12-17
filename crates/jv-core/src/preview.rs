//! Chuỗi xem trước (một dòng cây) và nội dung chi tiết (panel bên phải).
//!
//! Mọi hàm đều đọc một lượng byte có giới hạn: chuỗi 100 MB không bao giờ bị
//! decode toàn bộ chỉ để xem trước.

use std::io::{self, Write};
use std::sync::atomic::AtomicBool;

use crate::format::{self, Indent, Style};
use crate::index::Span;
use crate::navigator::{ChildEntry, Navigator};
use crate::path::decode_string;
use crate::scan::ValueKind;
use crate::Config;

/// Kết quả pretty-print của panel chi tiết dài tối đa bằng ngần này lần giá trị gốc
/// (giá trị lồng rất sâu sinh thụt lề khổng lồ → hiển thị raw thay vì treo UI).
const PRETTY_GROWTH_LIMIT: u64 = 4;

/// Số byte thô tối đa mỗi ký tự hiển thị có thể chiếm (escape `\uXXXX` = 6 byte).
const MAX_BYTES_PER_CHAR: usize = 6;

/// Chuỗi xem trước một dòng: object → `{N}`, array → `[N]`, chuỗi → `"…"` đã
/// decode, còn lại → văn bản thô. Tối đa `max_chars` ký tự, thêm `…` nếu bị cắt.
pub fn preview(nav: &Navigator, entry: &ChildEntry, max_chars: usize) -> String {
    let count = || nav.container_of(entry).map_or(0, |c| c.child_count);
    match entry.kind {
        ValueKind::Object => format!("{{{}}}", count()),
        ValueKind::Array => format!("[{}]", count()),
        ValueKind::String => format!(
            "\"{}\"",
            string_preview(nav.bytes(), entry.value, max_chars)
        ),
        _ => {
            let raw = slice(nav.bytes(), entry.value);
            let shown = &raw[..raw.len().min(max_chars)];
            one_line(
                &String::from_utf8_lossy(shown),
                max_chars,
                raw.len() > shown.len(),
            )
        }
    }
}

/// Một ô bảng: như [`preview`] nhưng chuỗi không có `"`, object / array hiện nội dung thô
/// (`[1,2]`) thay vì số phần tử. Tối đa `max_chars` ký tự.
pub fn cell_preview(nav: &Navigator, entry: &ChildEntry, max_chars: usize) -> String {
    let raw = slice(nav.bytes(), entry.value);
    match entry.kind {
        ValueKind::String => string_preview(nav.bytes(), entry.value, max_chars),
        _ => {
            let budget = (max_chars * MAX_BYTES_PER_CHAR) as u64;
            let shown = raw_prefix(raw, budget);
            let text = String::from_utf8_lossy(shown);
            let one = text.split_whitespace().collect::<Vec<_>>().join(" ");
            one_line(&one, max_chars, shown.len() < raw.len())
        }
    }
}

/// Nội dung chi tiết của một giá trị.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Detail {
    /// Văn bản hiển thị (pretty-print hoặc raw).
    pub text: String,
    /// Thông báo kèm theo (bị cắt bớt, lỗi cú pháp…).
    pub note: Option<String>,
    /// Độ dài chuỗi đã giải mã (chỉ có khi giá trị là chuỗi).
    pub length: Option<TextLength>,
}

/// Độ dài một chuỗi JSON sau khi giải mã escape — như `LENGTH` / `LENGTHB` của Oracle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextLength {
    /// Số ký tự Unicode.
    pub chars: u64,
    /// Số byte khi mã hoá UTF-8.
    pub bytes: u64,
}

/// Độ dài của chuỗi JSON `raw` (gồm cả dấu `"`); `None` nếu `raw` không phải chuỗi.
///
/// Chuỗi không có escape được đếm tại chỗ, không cấp phát; có escape thì giải mã trước
/// (`\u00e9` là 1 ký tự, 2 byte). Escape sai / UTF-8 hỏng → đếm theo cách hiển thị lossy.
pub fn string_length(raw: &[u8]) -> Option<TextLength> {
    let inner = raw.strip_prefix(b"\"")?.strip_suffix(b"\"")?;
    let count = |s: &str| TextLength {
        chars: s.chars().count() as u64,
        bytes: s.len() as u64,
    };
    if !inner.contains(&b'\\') {
        if let Ok(s) = std::str::from_utf8(inner) {
            return Some(count(s));
        }
    }
    let span = Span {
        start: 0,
        end: raw.len() as u64,
    };
    Some(count(&decode_string(raw, span)))
}

/// Giá trị ≤ `cfg.detail_max_bytes` → pretty-print (giữ nguyên thứ tự khoá và cách viết
/// số/chuỗi gốc); lớn hơn → `cfg.detail_raw_bytes` byte raw đầu tiên + thông báo kích
/// thước. Lỗi cú pháp hoặc kết quả quá dài → raw + thông báo.
pub fn detail(bytes: &[u8], value: Span, cfg: &Config) -> Detail {
    let raw = slice(bytes, value);
    let length = string_length(raw);
    if value.len() > cfg.detail_max_bytes {
        let head = raw_prefix(raw, cfg.detail_raw_bytes);
        return Detail {
            text: String::from_utf8_lossy(head).into_owned(),
            note: Some(crate::tr!(
                "Giá trị {0} — chỉ hiển thị {1} đầu (raw).",
                human_size(value.len()),
                human_size(head.len() as u64)
            )),
            length,
        };
    }
    let limit = cfg.detail_max_bytes.saturating_mul(PRETTY_GROWTH_LIMIT);
    let mut out = Limited::new(limit);
    let style = Style::Pretty(Indent::Spaces(2));
    let note = match format::write_formatted(raw, style, &mut out, &|_| {}, &AtomicBool::new(false))
    {
        Ok(_) => {
            let text = String::from_utf8_lossy(out.buf.trim_ascii_end()).into_owned();
            return Detail {
                text,
                note: None,
                length,
            };
        }
        Err(crate::JvError::Output { .. }) => {
            crate::tr!("Giá trị lồng quá sâu để định dạng đẹp; hiển thị raw.")
        }
        Err(_) => crate::tr!(
            "Giá trị này không phải JSON hợp lệ; hiển thị raw. Nhấn F7 để xem dòng, cột lỗi."
        ),
    };
    Detail {
        text: String::from_utf8_lossy(raw).into_owned(),
        note: Some(note),
        length,
    }
}

/// Bộ đệm ghi có giới hạn: vượt `limit` byte thì báo lỗi để dừng sớm.
struct Limited {
    buf: Vec<u8>,
    limit: u64,
}

impl Limited {
    fn new(limit: u64) -> Self {
        Self {
            buf: Vec::new(),
            limit,
        }
    }
}

impl Write for Limited {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if (self.buf.len() + data.len()) as u64 > self.limit {
            return Err(io::Error::other(crate::i18n::t("vượt giới hạn hiển thị")));
        }
        self.buf.extend_from_slice(data);
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// `1536` → `1.50 KiB`.
pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut v = bytes as f64;
    let mut unit = 0;
    while v >= 1024.0 && unit + 1 < UNITS.len() {
        v /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{v:.2} {}", UNITS[unit])
    }
}

/// `12345678` → `12.345.678` (phân tách hàng nghìn kiểu Việt Nam).
pub fn group_digits(n: u64) -> String {
    let digits = n.to_string();
    let sep = crate::i18n::lang().thousands_separator();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(sep);
        }
        out.push(ch);
    }
    out
}

fn slice(bytes: &[u8], span: Span) -> &[u8] {
    &bytes[span.start as usize..span.end as usize]
}

/// Tối đa `limit` byte đầu, lùi về ranh giới ký tự UTF-8 nếu cắt giữa ký tự.
fn raw_prefix(raw: &[u8], limit: u64) -> &[u8] {
    let n = raw.len().min(usize::try_from(limit).unwrap_or(usize::MAX));
    let head = &raw[..n];
    match std::str::from_utf8(head) {
        Err(e) if e.error_len().is_none() => &head[..e.valid_up_to()],
        _ => head,
    }
}

/// Nội dung chuỗi (không gồm `"`), chỉ decode tiền tố đủ cho `max_chars` ký tự.
fn string_preview(bytes: &[u8], span: Span, max_chars: usize) -> String {
    let budget = max_chars * MAX_BYTES_PER_CHAR + 2;
    if span.len() <= budget as u64 {
        return one_line(&decode_string(bytes, span), max_chars, false);
    }
    let prefix = raw_prefix(slice(bytes, span), budget as u64);
    one_line(&decode_prefix(prefix), max_chars, true)
}

/// Decode tiền tố chuỗi JSON (bắt đầu bằng `"`) bằng cách bỏ escape dở dang ở
/// cuối rồi đóng chuỗi. Không decode được → hiển thị lossy phần thô.
fn decode_prefix(prefix: &[u8]) -> String {
    // Đi tuần tự để biết ranh giới escape chính xác (`\\` vs `\"`); tiền tố ngắn nên rẻ.
    let (mut i, mut cut) = (1, 1);
    while i < prefix.len() {
        let step = match (prefix[i], prefix.get(i + 1)) {
            (b'\\', Some(b'u')) => 6,
            (b'\\', _) => 2,
            _ => 1,
        };
        if i + step > prefix.len() {
            break;
        }
        i += step;
        cut = i;
    }
    let mut buf = prefix[..cut].to_vec();
    buf.push(b'"');
    serde_json::from_slice::<String>(&buf)
        .unwrap_or_else(|_| String::from_utf8_lossy(&buf[1..buf.len() - 1]).into_owned())
}

/// Ghép thành một dòng: ký tự điều khiển hiện dạng escape (`\n`, `\u{1}`);
/// cắt ở `max_chars` ký tự, thêm `…` nếu bị cắt hoặc `more`.
fn one_line(text: &str, max_chars: usize, more: bool) -> String {
    let mut out = String::new();
    for (shown, c) in text.chars().enumerate() {
        if shown == max_chars {
            out.push('…');
            return out;
        }
        if c.is_control() {
            out.extend(c.escape_default());
        } else {
            out.push(c);
        }
    }
    if more {
        out.push('…');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::StructuralIndex;
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;

    fn nav(s: &[u8]) -> Navigator {
        let bytes = s.to_vec();
        let index = StructuralIndex::build(&bytes, &|_| {}, &AtomicBool::new(false)).unwrap();
        Navigator::new(Arc::new(bytes), Arc::new(index), 1000)
    }

    #[test]
    fn string_length_counts_chars_and_utf8_bytes_after_unescaping() {
        let len = |raw: &str| string_length(raw.as_bytes()).map(|l| (l.chars, l.bytes));
        assert_eq!(len(r#""""#), Some((0, 0)));
        assert_eq!(len(r#""KH0001""#), Some((6, 6)));
        assert_eq!(len(r#""Hà Nội""#), Some((6, 9)));
        assert_eq!(len(r#""Đắk Lắk""#), Some((7, 12)));
        assert_eq!(
            len(r#""a\"b\\c""#),
            Some((5, 5)),
            "escape tính theo ký tự đã giải mã"
        );
        assert_eq!(len(r#""\u00e9\n""#), Some((2, 3)));
        assert_eq!(
            len(r#""\ud83d\ude00""#),
            Some((1, 4)),
            "cặp surrogate là một ký tự"
        );
        assert_eq!(len("\"한국어\""), Some((3, 9)));
        assert_eq!(len("123"), None);
        assert_eq!(len("null"), None);
        assert_eq!(len("\""), None);
        let cfg = Config::default();
        let bytes = br#"{"a":"x\u00e9","b":5}"#;
        let d = detail(bytes, Span { start: 5, end: 14 }, &cfg);
        assert_eq!(d.length, Some(TextLength { chars: 2, bytes: 3 }));
        assert_eq!(
            detail(bytes, Span { start: 19, end: 20 }, &cfg).length,
            None
        );
    }

    fn previews(s: &[u8], max: usize) -> Vec<String> {
        let n = nav(s);
        let root = *n.container_of(&n.root_entry()).unwrap();
        n.children(&root)
            .map(|e| preview(&n, &e.unwrap(), max))
            .collect()
    }

    #[test]
    fn previews_by_kind() {
        let got = previews(
            // `{bs}` ghép riêng để có escape `\u1ec7` (ệ) trong dữ liệu.
            format!(
                r#"[{{"a":1,"b":2}},[1,2,3],[],"Vi{bs}u1ec7t \"x\"",-1.5e3,true,null]"#,
                bs = '\\'
            )
            .as_bytes(),
            120,
        );
        assert_eq!(
            got,
            [
                "{2}",
                "[3]",
                "[0]",
                r#""Việt "x"""#,
                "-1.5e3",
                "true",
                "null"
            ]
        );
    }

    #[test]
    fn string_preview_truncates_on_char_boundary() {
        let got = previews("[\"Tiếng Việt có dấu\"]".as_bytes(), 8);
        assert_eq!(got, ["\"Tiếng Vi…\""]);
        let exact = previews("[\"abcdefgh\"]".as_bytes(), 8);
        assert_eq!(exact, ["\"abcdefgh\""]);
    }

    #[test]
    fn control_chars_shown_as_escapes() {
        assert_eq!(
            previews(br#"["a\nb\tc\u0001"]"#, 120),
            [r#""a\nb\tc\u{1}""#]
        );
    }

    #[test]
    fn huge_string_preview_reads_only_a_prefix() {
        // Chuỗi dài, nhiều escape + ký tự nhiều byte, để kiểm tra cắt giữa escape / ký tự.
        for filler in ["\\u00e9", "ệ", "\\\\", "a"] {
            let s = format!("[\"{}\"]", filler.repeat(200_000));
            let got = &previews(s.as_bytes(), 120)[0];
            assert!(got.ends_with("…\""), "{filler}: {got}");
            assert_eq!(got.chars().count(), 120 + 3, "{filler}: {got}");
        }
    }

    #[test]
    fn invalid_utf8_preview_is_lossy() {
        let got = previews(b"[\"a\xffb\", 1]", 120);
        assert_eq!(got[0], "\"a\u{fffd}b\"");
    }

    #[test]
    fn long_number_is_truncated() {
        let s = format!("[{}]", "9".repeat(500));
        assert_eq!(previews(s.as_bytes(), 5), ["99999…"]);
    }

    fn span_of(s: &[u8]) -> Span {
        Span {
            start: 0,
            end: s.len() as u64,
        }
    }

    #[test]
    fn detail_pretty_prints_small_values() {
        let s = br#"{"a":[1,2],"b":"x"}"#;
        let d = detail(s, span_of(s), &Config::default());
        assert_eq!(
            d.text,
            "{\n  \"a\": [\n    1,\n    2\n  ],\n  \"b\": \"x\"\n}"
        );
        assert_eq!(d.note, None);
    }

    #[test]
    fn detail_of_large_value_shows_raw_head() {
        let s = format!("\"{}\"", "ệ".repeat(400_000)); // ~1,2 MB > 1 MB
        let cfg = Config::default();
        let d = detail(s.as_bytes(), span_of(s.as_bytes()), &cfg);
        assert!(d.text.len() as u64 <= cfg.detail_raw_bytes);
        assert!(
            d.text.len() as u64 > cfg.detail_raw_bytes - 4,
            "cắt đúng ranh giới ký tự"
        );
        assert!(!d.text.contains('\u{fffd}'));
        assert!(d.note.unwrap().contains("1.14 MiB"));
    }

    #[test]
    fn detail_of_broken_value_shows_raw_and_error() {
        let s = br#"{"a" 1}"#;
        let d = detail(s, span_of(s), &Config::default());
        assert_eq!(d.text, r#"{"a" 1}"#);
        assert!(d.note.unwrap().contains("F7"));
    }

    #[test]
    fn detail_keeps_key_order_and_raw_numbers() {
        let s = br#"{"z":1.50,"a":"\u00e9"}"#;
        let d = detail(s, span_of(s), &Config::default());
        assert_eq!(d.text, "{\n  \"z\": 1.50,\n  \"a\": \"\\u00e9\"\n}");
    }

    #[test]
    fn detail_of_too_deep_value_does_not_overflow() {
        let s = format!("{}1{}", "[".repeat(10_000), "]".repeat(10_000));
        let d = detail(s.as_bytes(), span_of(s.as_bytes()), &Config::default());
        assert_eq!(d.text, s, "thụt lề quá dài → hiển thị raw");
        assert!(d.note.unwrap().contains("lồng quá sâu"));
    }

    #[test]
    fn group_digits_cases() {
        assert_eq!(group_digits(0), "0");
        assert_eq!(group_digits(999), "999");
        assert_eq!(group_digits(1000), "1.000");
        assert_eq!(group_digits(12_345_678), "12.345.678");
    }

    #[test]
    fn human_size_units() {
        assert_eq!(human_size(0), "0 B");
        assert_eq!(human_size(512), "512 B");
        assert_eq!(human_size(1536), "1.50 KiB");
        assert_eq!(human_size(3 << 20), "3.00 MiB");
    }
}
