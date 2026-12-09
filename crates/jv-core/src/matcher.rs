//! Bộ tìm chuỗi con trong dữ liệu byte, ba chế độ ([`Options`]):
//! - phân biệt hoa thường và dấu: `memmem`;
//! - không phân biệt hoa thường ([`Folded`]): theo Unicode, đúng cả chữ có dấu tiếng Việt
//!   (`hà nội` khớp `HÀ NỘI`, `đ` khớp `Đ`). Chỉ gộp các cặp hoa/thường có **cùng độ dài
//!   UTF-8**, nên chỗ khớp dài đúng bằng câu tìm. Vài ký tự hiếm đổi độ dài khi đổi hoa
//!   thường (`ẞ`, `İ`, dấu Kelvin `K`) chỉ khớp đúng như gõ;
//! - bỏ dấu tiếng Việt ([`Loose`]): `ha noi` khớp `Hà Nội` dựng sẵn (NFC) lẫn tổ hợp (NFD,
//!   chữ gốc + dấu rời U+0300–U+036F), `d` khớp `đ`. Chỗ khớp dài ngắn khác nhau, tối đa
//!   [`Matcher::max_len`] byte.

use memchr::memmem::Finder;

/// Tuỳ chọn so khớp.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Options {
    /// Không phân biệt hoa thường.
    pub ignore_case: bool,
    /// Không phân biệt dấu tiếng Việt.
    pub ignore_accents: bool,
}

/// Bộ tìm đã chuẩn bị cho một câu tìm.
#[derive(Debug, Clone)]
pub enum Matcher {
    /// So từng byte.
    Exact(Box<Finder<'static>>),
    /// Không phân biệt hoa thường.
    Fold(Folded),
    /// Bỏ dấu (có thể kèm không phân biệt hoa thường).
    Loose(Box<Loose>),
}

impl Matcher {
    /// Bộ tìm `needle` theo `opts`; `needle` không phải UTF-8 thì so từng byte.
    pub fn new(needle: &[u8], opts: Options) -> Self {
        let text = std::str::from_utf8(needle).ok().filter(|t| !t.is_empty());
        let loose = text.filter(|_| opts.ignore_accents);
        if let Some(m) = loose.and_then(|t| Loose::new(t, opts.ignore_case)) {
            return Self::Loose(Box::new(m));
        }
        match text {
            Some(text) if opts.ignore_case => Self::Fold(Folded::new(text)),
            _ => Self::Exact(Box::new(Finder::new(needle).into_owned())),
        }
    }

    /// Độ dài (byte) tối đa của một chỗ khớp.
    pub fn max_len(&self) -> usize {
        match self {
            Self::Exact(f) => f.needle().len(),
            Self::Fold(f) => f.needle.len(),
            Self::Loose(f) => f.chars.len() * MAX_CHAR_BYTES,
        }
    }

    /// Câu tìm rỗng (không bao giờ khớp).
    pub fn is_empty(&self) -> bool {
        self.max_len() == 0
    }

    /// Chỗ khớp đầu tiên (trái nhất) trong `hay`: `(vị trí, độ dài)`.
    pub fn find(&self, hay: &[u8]) -> Option<(usize, usize)> {
        match self {
            Self::Exact(f) => f.find(hay).map(|i| (i, f.needle().len())),
            Self::Fold(f) => f.find(hay).map(|i| (i, f.needle.len())),
            Self::Loose(f) => f.find(hay),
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

/// Số dấu rời (U+0300–U+036F) tối đa sau mỗi chữ gốc: tiếng Việt dạng NFD có tối đa hai
/// (`ộ` = `o` + dấu nặng + dấu mũ).
const MAX_MARKS: usize = 2;
/// Số byte tối đa ứng với một ký tự của câu tìm khi bỏ dấu: ký tự (≤ 4) + dấu rời (2 × 2).
const MAX_CHAR_BYTES: usize = 4 + 2 * MAX_MARKS;

/// Câu tìm bỏ dấu tiếng Việt.
///
/// Neo theo một ký tự của câu tìm (ký tự có ít byte đầu khả dĩ nhất, thường là phụ âm),
/// rồi so ngược phần trước và so xuôi phần sau, từng ký tự, bỏ qua dấu rời.
#[derive(Debug, Clone)]
pub struct Loose {
    /// Câu tìm đã bỏ dấu (và chuyển chữ thường nếu không phân biệt hoa thường).
    chars: Vec<char>,
    ignore_case: bool,
    /// Chỉ số ký tự neo trong `chars`.
    anchor: usize,
    /// Các byte đầu khả dĩ của ký tự neo trong dữ liệu.
    leads: Vec<u8>,
    /// `leads` dạng bảng tra, dùng khi có hơn 3 byte (câu tìm toàn nguyên âm).
    is_lead: [bool; 256],
}

impl Loose {
    /// `None` khi câu tìm chỉ toàn dấu rời.
    fn new(text: &str, ignore_case: bool) -> Option<Self> {
        let chars: Vec<char> = text
            .chars()
            .filter(|&c| !is_mark(c))
            .map(|c| key(c, ignore_case))
            .collect();
        let (anchor, leads) = chars
            .iter()
            .map(|&c| lead_bytes(c, ignore_case))
            .enumerate()
            .min_by_key(|(_, leads)| leads.iter().map(|&b| frequency(b)).sum::<u32>())?;
        let mut is_lead = [false; 256];
        for &b in &leads {
            is_lead[usize::from(b)] = true;
        }
        Some(Self {
            chars,
            ignore_case,
            anchor,
            leads,
            is_lead,
        })
    }

    fn find(&self, hay: &[u8]) -> Option<(usize, usize)> {
        let mut from = 0;
        while from < hay.len() {
            let rest = &hay[from..];
            let p = from
                + match self.leads.len() {
                    0..=3 => find_any(&self.leads, rest),
                    _ => rest.iter().position(|&b| self.is_lead[usize::from(b)]),
                }?;
            if let Some(found) = self.match_at(hay, p) {
                return Some(found);
            }
            from = p + 1;
        }
        None
    }

    /// Chỗ khớp có ký tự neo bắt đầu tại `p`.
    fn match_at(&self, hay: &[u8], p: usize) -> Option<(usize, usize)> {
        let (before, rest) = self.chars.split_at(self.anchor);
        let start = self.match_back(&hay[..p], before)?;
        let len = self.match_forward(&hay[p..], rest)?;
        Some((start, p + len - start))
    }

    /// Phần đầu `hay` khớp `chars` (kèm dấu rời theo sau mỗi ký tự): số byte đã dùng.
    fn match_forward(&self, hay: &[u8], chars: &[char]) -> Option<usize> {
        let mut i = 0;
        for &n in chars {
            let (c, w) = decode(&hay[i..])?;
            if key(c, self.ignore_case) != n {
                return None;
            }
            i += w;
            i += marks_len(&hay[i..]);
        }
        Some(i)
    }

    /// Phần cuối `hay` khớp `chars`: vị trí bắt đầu của nó.
    fn match_back(&self, hay: &[u8], chars: &[char]) -> Option<usize> {
        let mut j = hay.len();
        for &n in chars.iter().rev() {
            let mut marks = 0;
            loop {
                let (c, w) = decode_last(&hay[..j])?;
                j -= w;
                if !is_mark(c) {
                    if key(c, self.ignore_case) != n {
                        return None;
                    }
                    break;
                }
                marks += 1;
                if marks > MAX_MARKS {
                    return None;
                }
            }
        }
        Some(j)
    }
}

/// Dấu rời (Combining Diacritical Marks).
fn is_mark(c: char) -> bool {
    matches!(c, '\u{300}'..='\u{36F}')
}

/// Khoá so sánh của một ký tự khi bỏ dấu.
fn key(c: char, ignore_case: bool) -> char {
    let base = strip(c);
    if ignore_case {
        fold(base)
    } else {
        base
    }
}

/// Chữ gốc (giữ hoa thường) của chữ có dấu tiếng Việt dựng sẵn; ký tự khác giữ nguyên.
fn strip(c: char) -> char {
    // Latin-1 U+00C0–U+00FF, chỉ chữ tiếng Việt ('-' = giữ nguyên); chữ thường lệch 0x20.
    const LATIN1: &[u8; 32] = b"aaaa----eee-ii----oooo---uu--y--";
    let u = u32::from(c);
    let base = match u {
        0xC0..=0xFF => LATIN1[(u & 0x1F) as usize],
        0x102 | 0x103 => b'a',
        0x110 | 0x111 => b'd',
        0x128 | 0x129 => b'i',
        0x168 | 0x169 | 0x1AF | 0x1B0 => b'u',
        0x1A0 | 0x1A1 => b'o',
        // Khối tiếng Việt: từng cặp hoa/thường, theo thứ tự a(12) e(8) i(2) o(12) u(7) y(4).
        0x1EA0..=0x1EF9 => match (u - 0x1EA0) / 2 {
            0..12 => b'a',
            12..20 => b'e',
            20..22 => b'i',
            22..34 => b'o',
            34..41 => b'u',
            _ => b'y',
        },
        _ => return c,
    };
    match base {
        b'-' => c,
        b if c.is_uppercase() => char::from(b.to_ascii_uppercase()),
        b => char::from(b),
    }
}

/// Các byte đầu khả dĩ của ký tự có khoá `n` trong dữ liệu.
fn lead_bytes(n: char, ignore_case: bool) -> Vec<u8> {
    let accented = (0xC0..=0xFF)
        .chain([0x102, 0x103, 0x110, 0x111, 0x128, 0x129, 0x168, 0x169])
        .chain([0x1A0, 0x1A1, 0x1AF, 0x1B0])
        .chain(0x1EA0..=0x1EF9)
        .filter_map(char::from_u32)
        .filter(|&c| key(c, ignore_case) == n);
    let same = if ignore_case { variants(n) } else { vec![n] };
    let mut leads: Vec<u8> = same
        .into_iter()
        .chain(accented)
        .map(|c| c.to_string().as_bytes()[0])
        .collect();
    leads.sort_unstable();
    leads.dedup();
    leads
}

/// Ký tự UTF-8 ở đầu `b` và độ dài của nó.
fn decode(b: &[u8]) -> Option<(char, usize)> {
    let w = match *b.first()? {
        0x00..=0x7F => return Some((char::from(b[0]), 1)),
        0xC2..=0xDF => 2,
        0xE0..=0xEF => 3,
        0xF0..=0xF4 => 4,
        _ => return None,
    };
    let c = std::str::from_utf8(b.get(..w)?).ok()?.chars().next()?;
    Some((c, w))
}

/// Ký tự UTF-8 ở cuối `b` và độ dài của nó.
fn decode_last(b: &[u8]) -> Option<(char, usize)> {
    let lowest = b.len().saturating_sub(4);
    let start = (lowest..b.len()).rev().find(|&i| b[i] & 0xC0 != 0x80)?;
    decode(&b[start..]).filter(|&(_, w)| start + w == b.len())
}

/// Số byte của các dấu rời (tối đa [`MAX_MARKS`]) ở đầu `b`.
fn marks_len(b: &[u8]) -> usize {
    let mut i = 0;
    for _ in 0..MAX_MARKS {
        match decode(&b[i..]) {
            Some((c, w)) if is_mark(c) => i += w,
            _ => break,
        }
    }
    i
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

    fn case(ignore_case: bool) -> Options {
        Options {
            ignore_case,
            ignore_accents: false,
        }
    }

    fn all(needle: &str, ignore_case: bool, hay: &str) -> Vec<usize> {
        let m = Matcher::new(needle.as_bytes(), case(ignore_case));
        let (mut out, mut from) = (Vec::new(), 0);
        while let Some((i, _)) = m.find(&hay.as_bytes()[from..]) {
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
            let m = Matcher::new(needle.as_bytes(), case(true));
            assert_eq!(m.max_len(), needle.len());
            if needle.len() == hay.len() {
                assert_eq!(
                    m.find(hay.as_bytes()),
                    Some((0, hay.len())),
                    "{needle} ~ {hay}"
                );
            }
        }
        // Đổi độ dài khi đổi hoa thường → chỉ khớp đúng như gõ.
        assert_eq!(all("k", true, "\u{212A}k"), ["\u{212A}".len()]);
    }

    #[test]
    fn empty_and_invalid_utf8() {
        assert!(Matcher::new(b"", case(true)).is_empty());
        let both = Options {
            ignore_case: true,
            ignore_accents: true,
        };
        assert!(Matcher::new(b"", both).is_empty());
        let m = Matcher::new(&[0xFF, b'A'], both);
        assert_eq!(m.find(&[b'x', 0xFF, b'A']), Some((1, 2)));
        assert_eq!(
            m.find(&[b'x', 0xFF, b'a']),
            None,
            "không phải UTF-8 → so từng byte"
        );
    }

    /// Mọi chỗ khớp bỏ dấu: (vị trí, đoạn khớp).
    fn loose(needle: &str, ignore_case: bool, hay: &str) -> Vec<(usize, String)> {
        let opts = Options {
            ignore_case,
            ignore_accents: true,
        };
        let m = Matcher::new(needle.as_bytes(), opts);
        let (mut out, mut from) = (Vec::new(), 0);
        while let Some((i, len)) = m.find(&hay.as_bytes()[from..]) {
            let at = from + i;
            assert!(len <= m.max_len());
            out.push((at, hay[at..at + len].to_string()));
            from = at + 1;
        }
        out
    }

    fn texts(found: Vec<(usize, String)>) -> Vec<String> {
        found.into_iter().map(|(_, t)| t).collect()
    }

    #[test]
    fn ignore_accents_nfc_nfd_and_d() {
        let nfd = "Ha\u{300} No\u{323}\u{302}i";
        let hay = format!("Hà Nội|ha noi|HÀ NỘI|{nfd}|Đà Nẵng|da nang|Hải");
        assert_eq!(
            texts(loose("ha noi", true, &hay)),
            ["Hà Nội", "ha noi", "HÀ NỘI", nfd]
        );
        assert_eq!(
            texts(loose("Hà Nội", true, &hay)),
            texts(loose("ha noi", true, &hay))
        );
        assert_eq!(texts(loose("da nang", true, &hay)), ["Đà Nẵng", "da nang"]);
        // Phân biệt hoa thường nhưng bỏ dấu.
        assert_eq!(texts(loose("Ha Noi", false, &hay)), ["Hà Nội", nfd]);
        // Chữ cuối kéo theo dấu rời của nó.
        assert_eq!(texts(loose("no", true, nfd)), ["No\u{323}\u{302}"]);
    }

    #[test]
    fn ignore_accents_vowel_only_and_marks_only() {
        // Câu tìm toàn nguyên âm: không neo được bằng memchr, vẫn đúng.
        assert_eq!(texts(loose("ai", true, "x Ái ại ai")), ["Ái", "ại", "ai"]);
        // Chỉ có dấu rời → so từng byte.
        assert_eq!(loose("\u{301}", true, "a\u{301}").len(), 1);
        // Không khớp giữa chừng một chữ tổ hợp, không lấy dấu rời làm chữ.
        assert!(loose("ab", true, "a\u{301}\u{301}\u{301}b").is_empty());
    }

    #[test]
    fn strip_covers_vietnamese_letters() {
        let groups = [
            ("aàáảãạăằắẳẵặâầấẩẫậ", 'a'),
            ("eèéẻẽẹêềếểễệ", 'e'),
            ("iìíỉĩị", 'i'),
            ("oòóỏõọôồốổỗộơờớởỡợ", 'o'),
            ("uùúủũụưừứửữự", 'u'),
            ("yỳýỷỹỵ", 'y'),
            ("dđ", 'd'),
        ];
        for (letters, base) in groups {
            for c in letters.chars() {
                assert_eq!(strip(c), base, "{c}");
                let upper = c.to_uppercase().next().unwrap();
                assert_eq!(strip(upper), base.to_ascii_uppercase(), "{upper}");
            }
        }
        for c in ['ä', 'ç', 'ñ', 'ß', '×', 'Æ'] {
            assert_eq!(strip(c), c);
        }
    }
}
