//! Bộ tìm chuỗi con trong dữ liệu byte: phân biệt hoa thường (`memmem`) hoặc không phân biệt
//! (theo Unicode, đúng cả chữ có dấu tiếng Việt: `hà nội` khớp `HÀ NỘI`, `đ` khớp `Đ`).
//!
//! Chỉ gộp các cặp hoa/thường có **cùng độ dài UTF-8** (gần như mọi chữ Latin, Hy Lạp,
//! Kirin); vì vậy chỗ khớp luôn dài đúng bằng câu tìm và các khối tìm gối nhau
//! `len - 1` byte như cũ. Vài ký tự hiếm đổi độ dài khi đổi hoa thường (`ẞ`, `İ`, dấu
//! Kelvin `K`) chỉ khớp đúng như gõ.

use memchr::memmem::Finder;

/// Bộ tìm đã chuẩn bị cho một câu tìm.
#[derive(Debug, Clone)]
pub enum Matcher {
    /// So từng byte.
    Exact(Box<Finder<'static>>),
    /// Không phân biệt hoa thường.
    Fold(Folded),
}

impl Matcher {
    /// Bộ tìm `needle`; `ignore_case` → không phân biệt hoa thường (`needle` phải là UTF-8,
    /// nếu không thì so từng byte).
    pub fn new(needle: &[u8], ignore_case: bool) -> Self {
        match std::str::from_utf8(needle) {
            Ok(text) if ignore_case && !needle.is_empty() => Self::Fold(Folded::new(text)),
            _ => Self::Exact(Box::new(Finder::new(needle).into_owned())),
        }
    }

    /// Độ dài (byte) của mọi chỗ khớp.
    pub fn len(&self) -> usize {
        match self {
            Self::Exact(f) => f.needle().len(),
            Self::Fold(f) => f.needle.len(),
        }
    }

    /// Câu tìm rỗng (không bao giờ khớp).
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Vị trí chỗ khớp đầu tiên trong `hay`.
    pub fn find(&self, hay: &[u8]) -> Option<usize> {
        match self {
            Self::Exact(f) => f.find(hay),
            Self::Fold(f) => f.find(hay),
        }
    }
}

/// Câu tìm không phân biệt hoa thường.
#[derive(Debug, Clone)]
pub struct Folded {
    /// Câu tìm đã chuyển về chữ thường (`fold`).
    needle: String,
    /// Byte neo: vị trí trong câu tìm và các giá trị byte có thể có ở đó (1–2 giá trị).
    anchor: (usize, Vec<u8>),
}

impl Folded {
    fn new(text: &str) -> Self {
        let needle: String = text.chars().map(fold).collect();
        let anchor = rarest_position(&needle);
        Self { needle, anchor }
    }

    fn find(&self, hay: &[u8]) -> Option<usize> {
        let (at, ref bytes) = self.anchor;
        let mut from = at;
        while from < hay.len() {
            let p = from + find_any(bytes, &hay[from..])?;
            let start = p - at;
            if self.matches_at(&hay[start..]) {
                return Some(start);
            }
            from = p + 1;
        }
        None
    }

    fn matches_at(&self, hay: &[u8]) -> bool {
        let n = self.needle.len();
        if hay.len() < n {
            return false;
        }
        if self.needle.is_ascii() {
            return hay[..n].eq_ignore_ascii_case(self.needle.as_bytes());
        }
        std::str::from_utf8(&hay[..n]).is_ok_and(|s| s.chars().map(fold).eq(self.needle.chars()))
    }
}

/// Chữ thường tương ứng nếu cùng độ dài UTF-8, ngược lại giữ nguyên.
fn fold(c: char) -> char {
    let mut lower = c.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some(l), None) if l.len_utf8() == c.len_utf8() => l,
        _ => c,
    }
}

/// Các ký tự có `fold` bằng `c` (đã fold): chính nó và chữ hoa cùng độ dài.
fn variants(c: char) -> Vec<char> {
    let mut upper = c.to_uppercase();
    let up = match (upper.next(), upper.next()) {
        (Some(u), None) if u != c && fold(u) == c => Some(u),
        _ => None,
    };
    std::iter::once(c).chain(up).collect()
}

/// Vị trí byte trong câu tìm dùng làm neo cho `memchr`: tập byte có thể xuất hiện ở đó
/// (qua mọi biến thể hoa thường) ít gặp nhất trong dữ liệu JSON thường.
fn rarest_position(needle: &str) -> (usize, Vec<u8>) {
    let mut best: Option<(u32, usize, Vec<u8>)> = None;
    for (start, c) in needle.char_indices() {
        let encoded: Vec<Vec<u8>> = variants(c)
            .into_iter()
            .map(|v| v.to_string().into_bytes())
            .collect();
        for k in 0..c.len_utf8() {
            let mut set: Vec<u8> = encoded.iter().map(|e| e[k]).collect();
            set.dedup();
            let score = set.iter().map(|&b| frequency(b)).sum();
            if best.as_ref().is_none_or(|(s, ..)| score < *s) {
                best = Some((score, start + k, set));
            }
        }
    }
    best.map_or((0, Vec::new()), |(_, at, set)| (at, set))
}

/// Ước lượng độ phổ biến của một byte trong JSON (càng lớn càng hay gặp).
fn frequency(b: u8) -> u32 {
    match b {
        b'"' | b',' | b':' | b' ' => 255,
        b'0'..=b'9' | b'a'..=b'z' => 200,
        b'A'..=b'Z' | b'{' | b'}' | b'[' | b']' | b'.' | b'\n' => 150,
        // Byte đầu của chữ có dấu tiếng Việt (Latin-1, Latin mở rộng, U+1Exx).
        0xC3 | 0xC4 | 0xC5 | 0xC6 | 0xE1 => 150,
        0x00..=0x7F => 100,
        _ => 50,
    }
}

fn find_any(set: &[u8], hay: &[u8]) -> Option<usize> {
    match *set {
        [a] => memchr::memchr(a, hay),
        [a, b] => memchr::memchr2(a, b, hay),
        [a, b, c, ..] => memchr::memchr3(a, b, c, hay),
        [] => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(needle: &str, ignore_case: bool, hay: &str) -> Vec<usize> {
        let m = Matcher::new(needle.as_bytes(), ignore_case);
        let (mut out, mut from) = (Vec::new(), 0);
        while let Some(i) = m.find(&hay.as_bytes()[from..]) {
            out.push(from + i);
            from += i + 1;
        }
        out
    }

    #[test]
    fn ascii_and_vietnamese_ignore_case() {
        let hay = r#"{"tp":"HÀ NỘI","x":"hà nội","y":"Hà Nội","z":"ha noi","đ":"ĐÀ NẴNG"}"#;
        let pos = |s: &str| hay.find(s).unwrap();
        assert_eq!(
            all("hà nội", true, hay),
            [pos("HÀ NỘI"), pos("hà nội"), pos("Hà Nội")]
        );
        assert_eq!(all("HÀ NỘI", true, hay), all("hà nội", true, hay));
        assert_eq!(all("hà nội", false, hay), [pos("hà nội")]);
        assert_eq!(all("đà", true, hay), [pos("ĐÀ")]);
        assert_eq!(all("TP", true, hay), [pos("tp")]);
        assert_eq!(all("Đ", true, hay), [pos("đ"), pos("ĐÀ")]);
    }

    #[test]
    fn match_length_equals_needle_length() {
        for (needle, hay) in [("ầ", "Ầ"), ("ǅ", "ǆ"), ("Σ", "σ"), ("ÿ", "Ÿ")] {
            let m = Matcher::new(needle.as_bytes(), true);
            assert_eq!(m.len(), needle.len());
            if needle.len() == hay.len() {
                assert_eq!(m.find(hay.as_bytes()), Some(0), "{needle} ~ {hay}");
            }
        }
        // Đổi độ dài khi đổi hoa thường → chỉ khớp đúng như gõ.
        assert_eq!(all("k", true, "\u{212A}k"), ["\u{212A}".len()]);
    }

    #[test]
    fn empty_and_invalid_utf8() {
        assert!(Matcher::new(b"", true).is_empty());
        let m = Matcher::new(&[0xFF, b'A'], true);
        assert_eq!(m.find(&[b'x', 0xFF, b'A']), Some(1));
        assert_eq!(
            m.find(&[b'x', 0xFF, b'a']),
            None,
            "không phải UTF-8 → so từng byte"
        );
    }
}
