use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};

use super::*;

#[test]
fn fill_replaces_numbered_slots_in_any_order() {
    assert_eq!(fill("{1} rồi {0}", &[&"a", &2]), "2 rồi a");
    assert_eq!(fill("{0}{0}", &[&"x"]), "xx");
    // Ngoặc không phải chỗ trống (JSON mẫu) giữ nguyên; thiếu tham số cũng giữ nguyên.
    assert_eq!(fill("[], {}, {\"k\": 1}", &[]), "[], {}, {\"k\": 1}");
    assert_eq!(fill("{0} {5} {", &[&1]), "1 {5} {");
}

#[test]
fn translate_falls_back_to_vietnamese_and_is_per_thread() {
    assert_eq!(translate(Lang::En, "không có câu này"), "không có câu này");
    assert_eq!(translate(Lang::En, "file rỗng"), "empty file");
    assert_eq!(lang(), Lang::Vi);
    set_lang(Lang::Zh);
    assert_eq!(
        crate::tr!("dấu đóng thừa tại offset {0}", 7),
        "偏移 7 处有多余的闭合符号"
    );
    let other = std::thread::spawn(lang).join().ok();
    assert_eq!(other, Some(Lang::Vi), "luồng mới mặc định tiếng Việt");
    set_lang(Lang::Vi);
}

#[test]
fn lang_codes_round_trip() {
    for l in Lang::ALL {
        assert_eq!(Lang::from_code(l.code()), Some(l));
    }
    assert_eq!(Lang::from_code(" EN\n"), Some(Lang::En));
    assert_eq!(Lang::from_code("fr"), Some(Lang::Fr));
    assert_eq!(Lang::from_code(" ES "), Some(Lang::Es));
    assert_eq!(Lang::from_code("de"), None);
}

#[test]
fn group_digits_follows_language() {
    set_lang(Lang::En);
    assert_eq!(crate::preview::group_digits(1_234_567), "1,234,567");
    set_lang(Lang::Fr);
    assert_eq!(
        crate::preview::group_digits(1_234_567),
        "1\u{a0}234\u{a0}567"
    );
    set_lang(Lang::Es);
    assert_eq!(crate::preview::group_digits(1_234_567), "1.234.567");
    set_lang(Lang::Vi);
    assert_eq!(crate::preview::group_digits(1_234_567), "1.234.567");
}

/// Các chỗ trống `{N}` trong một câu.
fn slots(s: &str) -> BTreeSet<usize> {
    let mut out = BTreeSet::new();
    let mut rest = s;
    while let Some(open) = rest.find('{') {
        rest = &rest[open + 1..];
        if let Some(n) = rest.find('}').and_then(|c| rest[..c].parse().ok()) {
            out.insert(n);
        }
    }
    out
}

fn has(s: &str, ranges: &[(u32, u32)]) -> bool {
    s.chars()
        .any(|c| ranges.iter().any(|&(a, b)| (a..=b).contains(&(c as u32))))
}

const HANGUL: &[(u32, u32)] = &[(0xAC00, 0xD7A3)];
const HAN: &[(u32, u32)] = &[(0x4E00, 0x9FFF)];

#[test]
fn catalog_rows_are_complete_and_consistent() {
    let mut seen = HashSet::new();
    for row in catalog::ENTRIES {
        let [vi, en, ko, zh, fr, es] = *row;
        assert!(seen.insert(vi), "khoá trùng: {vi}");
        for (name, text) in [("en", en), ("ko", ko), ("zh", zh), ("fr", fr), ("es", es)] {
            assert!(!text.trim().is_empty(), "{name} rỗng: {vi}");
            assert_eq!(slots(text), slots(vi), "{name} lệch chỗ trống: {vi}");
        }
        // Ví dụ tiếng Việt ("Hà Nội") trong bản dịch là hợp lệ; chỉ cấm để nguyên câu gốc.
        let viet = vi.chars().any(|c| !c.is_ascii() && c.is_alphabetic());
        for (name, text) in [("en", en), ("fr", fr), ("es", es)] {
            assert!(!viet || text != vi, "{name} chưa dịch: {vi}");
        }
        assert!(has(ko, HANGUL), "ko không có chữ Hàn: {vi} → {ko}");
        assert!(has(zh, HAN), "zh không có chữ Hán: {vi} → {zh}");
    }
}

/// Literal chuỗi trong một file Rust (bỏ comment, ký tự, khối `mod tests`), kèm cờ
/// "nằm ngay trong `t(`, `tr!(` hoặc `k(`".
fn literals(src: &str) -> Vec<(String, bool)> {
    // Chỉ bỏ khối `mod tests { … }` ở cuối file (khai báo `#[cfg(test)] mod x;` thì quét tiếp).
    let src = src
        .split("\n#[cfg(test)]\nmod tests {")
        .next()
        .unwrap_or(src);
    let chars: Vec<char> = src.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '/' if chars.get(i + 1) == Some(&'/') => {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
            }
            '\'' => {
                i += match (chars.get(i + 1), chars.get(i + 2)) {
                    (Some('\\'), _) => (i + 2..chars.len())
                        .find(|&j| chars[j] == '\'')
                        .map_or(1, |j| j - i + 1),
                    (_, Some('\'')) => 3,
                    _ => 1,
                };
                continue;
            }
            '"' => {
                let before: String = chars[..i].iter().collect();
                let before = before.trim_end();
                let word = before.trim_end_matches('(');
                let call = before.ends_with('(')
                    && (word.ends_with("tr!") || word.ends_with('t') || word.ends_with('k'));
                let ident = word
                    .strip_suffix("tr!")
                    .or_else(|| word.strip_suffix('t'))
                    .or_else(|| word.strip_suffix('k'))
                    .unwrap_or(word);
                let marked = call && !ident.ends_with(|c: char| c.is_alphanumeric() || c == '_');
                let (text, end) = unescape(&chars, i + 1);
                out.push((text, marked));
                i = end;
            }
            _ => {}
        }
        i += 1;
    }
    out
}

/// Đọc nội dung literal bắt đầu ở `i` (sau `"`); trả (nội dung, vị trí `"` đóng).
fn unescape(chars: &[char], mut i: usize) -> (String, usize) {
    let mut out = String::new();
    while i < chars.len() && chars[i] != '"' {
        if chars[i] != '\\' {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        let c = chars.get(i + 1).copied().unwrap_or('\\');
        i += 2;
        match c {
            'n' => out.push('\n'),
            't' => out.push('\t'),
            'r' => out.push('\r'),
            '0' => out.push('\0'),
            'u' => {
                let close = (i..chars.len()).find(|&j| chars[j] == '}').unwrap_or(i);
                let hex: String = chars[i + 1..close].iter().collect();
                out.extend(u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32));
                i = close + 1;
            }
            '\n' => {
                while i < chars.len() && chars[i].is_whitespace() {
                    i += 1;
                }
            }
            other => out.push(other),
        }
    }
    (out, i)
}

fn rust_files(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|d| d.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    files.retain(|p| p.extension().is_some_and(|e| e == "rs"));
    files.sort();
    files
}

/// Câu cần dịch trong mã nguồn lõi và giao diện (literal có chữ không phải ASCII, hoặc đặt
/// trong `t(…)` / `tr!(…)` / `k(…)`), và các câu tiếng Việt ở giao diện **chưa bọc** — lõi
/// được phép để lý do lỗi dạng khoá thô vì dịch lúc in (`JvError` `Display`).
fn source_keys() -> (BTreeSet<String>, Vec<String>) {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let skip = ["i18n.rs", "ui_tests.rs"];
    let mut keys = BTreeSet::new();
    let mut unwrapped = Vec::new();
    for dir in ["jv-core/src", "jv-gui/src"] {
        for file in rust_files(&crates.join(dir)) {
            let name = file.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if skip.contains(&name) {
                continue;
            }
            // Git trên Windows có thể checkout với CRLF: chuẩn hoá để nhận ra `mod tests {`.
            let src = std::fs::read_to_string(&file)
                .unwrap_or_default()
                .replace("\r\n", "\n");
            for (text, marked) in literals(&src) {
                let viet = text.chars().any(|c| !c.is_ascii() && c.is_alphabetic());
                if viet && !marked && dir == "jv-gui/src" {
                    unwrapped.push(format!("{name}: {text:?}"));
                }
                if viet || marked {
                    keys.insert(text);
                }
            }
        }
    }
    (keys, unwrapped)
}

#[test]
fn every_source_string_has_a_translation_and_none_is_stale() {
    let (keys, unwrapped) = source_keys();
    assert!(keys.len() > 200, "quét được quá ít câu: {}", keys.len());
    assert!(
        unwrapped.is_empty(),
        "câu tiếng Việt ở giao diện chưa bọc t(…) / tr!(…) / k(…):\n{}",
        unwrapped.join("\n")
    );
    let missing: Vec<&String> = keys
        .iter()
        .filter(|k| !table().contains_key(k.as_str()))
        .collect();
    assert!(
        missing.is_empty(),
        "{} câu chưa có bản dịch:\n{}",
        missing.len(),
        missing
            .iter()
            .map(|k| format!("{k:?}"))
            .collect::<Vec<_>>()
            .join("\n")
    );
    let stale: Vec<&str> = catalog::ENTRIES
        .iter()
        .map(|r| r[0])
        .filter(|vi| !keys.contains(*vi))
        .collect();
    assert!(
        stale.is_empty(),
        "bản dịch thừa (câu gốc không còn): {stale:?}"
    );
}
