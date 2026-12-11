//! Thống kê trường của một mảng (data profiling): quét **toàn bộ** phần tử, mỗi trường (cột
//! làm phẳng như [`crate::table`]) đếm số lần có mặt / thiếu / `null`, các kiểu giá trị, min/max
//! của số, độ dài chuỗi, số giá trị khác nhau và các giá trị phổ biến nhất.
//!
//! Giá trị phổ biến dùng thuật toán Misra–Gries với [`TRACKED`] bộ đếm mỗi trường: bộ nhớ có
//! giới hạn, chi phí trung bình O(1) mỗi giá trị. Trường có không quá [`TRACKED`] giá trị khác
//! nhau thì số đếm chính xác; nhiều hơn thì là cận dưới (đánh dấu `≈`).

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::error::{JvError, Result};
use crate::i18n::t;
use crate::navigator::{ChildEntry, Navigator};
use crate::preview::group_digits;
use crate::scan::ValueKind;
use crate::table::{
    array_of, column_label, flatten, kind_name, span_bytes, unquote, CHECK_EVERY, MAX_COLUMNS,
};

/// Số bộ đếm giá trị phổ biến mỗi trường.
pub const TRACKED: usize = 256;
/// Số giá trị phổ biến hiển thị.
pub const TOP: usize = 5;
/// Giá trị dài hơn chừng này ký tự bị cắt khi đếm (giữ RAM nhỏ).
const VALUE_CHARS: usize = 60;
/// Thứ tự kiểu khi hiển thị.
const KINDS: [ValueKind; 6] = [
    ValueKind::String,
    ValueKind::Number,
    ValueKind::Bool,
    ValueKind::Null,
    ValueKind::Object,
    ValueKind::Array,
];

/// Tên cột của bảng thống kê (dùng cho TSV và giao diện).
pub const HEADER: [&str; 10] = [
    "truong",
    "co",
    "thieu",
    "null",
    "kieu",
    "nho_nhat",
    "lon_nhat",
    "do_dai",
    "so_gia_tri_khac",
    "pho_bien",
];

/// Thống kê một trường.
#[derive(Debug, Clone, Default)]
pub struct FieldStats {
    /// Tên trường (`addr.city`).
    pub name: String,
    /// Số phần tử có trường này.
    pub present: u64,
    /// Số lần gặp theo kiểu, thứ tự như [`ValueKind`] trong `KINDS`.
    kinds: [u64; 6],
    /// Min / max của các giá trị số.
    pub number: Option<(f64, f64)>,
    /// Min / max độ dài (ký tự) của các chuỗi.
    pub length: Option<(usize, usize)>,
    counter: TopCounter,
}

/// Kết quả thống kê một mảng.
#[derive(Debug, Clone)]
pub struct Profile {
    /// Số phần tử của mảng.
    pub rows: u64,
    /// Các trường theo thứ tự gặp.
    pub fields: Vec<FieldStats>,
    /// Có trường bị bỏ vì vượt [`MAX_COLUMNS`].
    pub capped: bool,
}

/// Thống kê mảng `entry`; gọi `progress(byte đã duyệt trong mảng)` định kỳ.
pub fn profile(
    nav: &Navigator,
    entry: &ChildEntry,
    progress: &dyn Fn(u64),
    cancel: &AtomicBool,
) -> Result<Profile> {
    let array = array_of(nav, entry)?;
    let bytes = nav.bytes();
    let mut out = Profile {
        rows: 0,
        fields: Vec::new(),
        capped: false,
    };
    let mut lookup: HashMap<String, usize> = HashMap::new();
    for child in nav.children(&array) {
        let child = child?;
        if out.rows.is_multiple_of(CHECK_EVERY) {
            if cancel.load(Ordering::Relaxed) {
                return Err(JvError::Cancelled);
            }
            progress(child.value.start - array.start);
        }
        flatten(nav, &child, &mut |name, value| {
            let col = match lookup.get(name) {
                Some(&col) => col,
                None if out.fields.len() == MAX_COLUMNS => {
                    out.capped = true;
                    return Ok(());
                }
                None => {
                    lookup.insert(name.to_string(), out.fields.len());
                    out.fields.push(FieldStats::named(name));
                    out.fields.len() - 1
                }
            };
            out.fields[col].add(bytes, value, out.rows);
            Ok(())
        })?;
        out.rows += 1;
    }
    progress(array.span().len());
    Ok(out)
}

impl FieldStats {
    fn named(name: &str) -> Self {
        Self {
            name: name.to_string(),
            ..Self::default()
        }
    }

    /// Ghi nhận một giá trị của phần tử thứ `row` (khoá trùng trong cùng phần tử: tính lần đầu).
    fn add(&mut self, bytes: &[u8], value: &ChildEntry, row: u64) {
        if self.counter.last_row == Some(row) {
            return;
        }
        self.counter.last_row = Some(row);
        self.present += 1;
        let slot = KINDS.iter().position(|&k| k == value.kind).unwrap_or(0);
        self.kinds[slot] += 1;
        let raw = span_bytes(bytes, value.value);
        let text: Cow<str> = match value.kind {
            ValueKind::String => unquote(bytes, value.value),
            ValueKind::Number | ValueKind::Bool | ValueKind::Null => String::from_utf8_lossy(raw),
            // Object / mảng: chỉ đếm kiểu.
            ValueKind::Object | ValueKind::Array => return,
        };
        match value.kind {
            ValueKind::String => {
                let n = text.chars().count();
                self.length = Some(self.length.map_or((n, n), |(a, b)| (a.min(n), b.max(n))));
            }
            ValueKind::Number => {
                if let Ok(x) = text.parse::<f64>() {
                    self.number = Some(self.number.map_or((x, x), |(a, b)| (a.min(x), b.max(x))));
                }
            }
            _ => {}
        }
        self.counter.add(&clip(&text));
    }

    /// Số phần tử thiếu trường này trong mảng `rows` phần tử.
    pub fn missing(&self, rows: u64) -> u64 {
        rows.saturating_sub(self.present)
    }

    /// Số lần là `null`.
    pub fn nulls(&self) -> u64 {
        self.count(ValueKind::Null)
    }

    /// Số lần gặp kiểu `kind`.
    pub fn count(&self, kind: ValueKind) -> u64 {
        KINDS
            .iter()
            .position(|&k| k == kind)
            .map_or(0, |i| self.kinds[i])
    }

    /// Có nhiều hơn một kiểu (bỏ qua `null`), ví dụ lúc số lúc chuỗi.
    pub fn mixed_kinds(&self) -> bool {
        KINDS
            .iter()
            .zip(self.kinds)
            .filter(|&(&k, n)| k != ValueKind::Null && n > 0)
            .count()
            > 1
    }

    /// Các kiểu và tỉ lệ, ví dụ `số 98%, chuỗi 2%`.
    pub fn kinds_text(&self) -> String {
        let total = self.present.max(1) as f64;
        let mut parts: Vec<(u64, String)> = KINDS
            .iter()
            .zip(self.kinds)
            .filter(|&(_, n)| n > 0)
            .map(|(&k, n)| {
                (
                    n,
                    format!("{} {}", t(kind_name(k)), percent(n as f64 / total)),
                )
            })
            .collect();
        parts.sort_by_key(|p| std::cmp::Reverse(p.0));
        parts
            .into_iter()
            .map(|(_, s)| s)
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// Các giá trị phổ biến nhất kèm số lần (giảm dần).
    pub fn top(&self) -> Vec<(&str, u64)> {
        self.counter.top(TOP)
    }

    /// Số giá trị khác nhau: `(n, true)` nếu chính xác, `(TRACKED, false)` nếu nhiều hơn.
    pub fn distinct(&self) -> (usize, bool) {
        match self.counter.overflowed {
            false => (self.counter.counts.len(), true),
            true => (TRACKED, false),
        }
    }

    /// Một dòng của bảng thống kê, theo [`HEADER`].
    pub fn cells(&self, rows: u64) -> [String; 10] {
        let num = |f: fn(&(f64, f64)) -> f64| {
            self.number
                .as_ref()
                .map(f)
                .map_or(String::new(), fmt_number)
        };
        let (distinct, exact) = self.distinct();
        let approx = if exact { "" } else { "≈" };
        let top = self
            .top()
            .iter()
            .map(|(v, n)| format!("{v} ({approx}{})", group_digits(*n)))
            .collect::<Vec<_>>()
            .join(", ");
        [
            column_label(&self.name).to_string(),
            group_digits(self.present),
            group_digits(self.missing(rows)),
            group_digits(self.nulls()),
            self.kinds_text(),
            num(|r| r.0),
            num(|r| r.1),
            self.length
                .map_or(String::new(), |(a, b)| format!("{a}–{b}")),
            match (exact, distinct) {
                (true, 0) => String::new(),
                (true, n) => group_digits(n as u64),
                (false, _) => format!("> {TRACKED}"),
            },
            top,
        ]
    }
}

impl Profile {
    /// Cả bảng dạng TSV (dòng tiêu đề + mỗi trường một dòng), dán thẳng vào Excel.
    pub fn to_tsv(&self) -> String {
        let mut out = HEADER.join("\t");
        out.push('\n');
        for f in &self.fields {
            let cells = f
                .cells(self.rows)
                .map(|c| c.replace(['\t', '\n', '\r'], " "));
            out.push_str(&cells.join("\t"));
            out.push('\n');
        }
        out
    }
}

/// Đếm giá trị phổ biến (Misra–Gries, tối đa [`TRACKED`] bộ đếm).
#[derive(Debug, Clone, Default)]
struct TopCounter {
    counts: HashMap<String, u64>,
    /// Đã từng phải giảm đếm (số đếm là cận dưới, số giá trị khác nhau > [`TRACKED`]).
    overflowed: bool,
    /// Phần tử cuối đã ghi nhận (bỏ khoá trùng trong cùng phần tử).
    last_row: Option<u64>,
}

impl TopCounter {
    fn add(&mut self, value: &str) {
        if let Some(n) = self.counts.get_mut(value) {
            *n += 1;
            return;
        }
        if self.counts.len() < TRACKED {
            self.counts.insert(value.to_string(), 1);
            return;
        }
        // Đầy: giảm mọi bộ đếm 1 và bỏ bộ về 0 (giá trị mới cũng bị "trừ" luôn).
        self.overflowed = true;
        self.counts.retain(|_, n| {
            *n -= 1;
            *n > 0
        });
    }

    fn top(&self, k: usize) -> Vec<(&str, u64)> {
        let mut all: Vec<(&str, u64)> = self.counts.iter().map(|(v, &n)| (v.as_str(), n)).collect();
        all.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        // Giá trị chỉ gặp một lần không có gì "phổ biến" (ví dụ cột mã định danh).
        all.retain(|&(_, n)| n > 1 || self.counts.len() <= k);
        all.truncate(k);
        all
    }
}

/// Tối đa [`VALUE_CHARS`] ký tự, thêm `…` nếu bị cắt; ký tự điều khiển thành dấu cách.
fn clip(text: &str) -> Cow<'_, str> {
    let fits = text.chars().take(VALUE_CHARS + 1).count() <= VALUE_CHARS;
    if fits && !text.contains(char::is_control) {
        return Cow::Borrowed(text);
    }
    let mut out: String = text
        .chars()
        .take(VALUE_CHARS)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    if !fits {
        out.push('…');
    }
    Cow::Owned(out)
}

fn percent(x: f64) -> String {
    let p = x * 100.0;
    if p > 0.0 && p < 1.0 {
        "<1%".to_string()
    } else {
        format!("{p:.0}%")
    }
}

/// Số gọn: nguyên thì không có phần thập phân.
fn fmt_number(x: f64) -> String {
    if x.fract() == 0.0 && x.abs() < 1e15 {
        format!("{x:.0}")
    } else {
        format!("{x}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::StructuralIndex;
    use std::sync::Arc;

    fn run(json: &str) -> Profile {
        let bytes = json.as_bytes().to_vec();
        let index = StructuralIndex::build(&bytes, &|_| {}, &AtomicBool::new(false)).unwrap();
        let nav = Navigator::new(Arc::new(bytes), Arc::new(index), 2);
        profile(&nav, &nav.root_entry(), &|_| {}, &AtomicBool::new(false)).unwrap()
    }

    fn field<'a>(p: &'a Profile, name: &str) -> &'a FieldStats {
        p.fields.iter().find(|f| f.name == name).unwrap()
    }

    #[test]
    fn counts_presence_kinds_ranges_and_top_values() {
        let p = run(r#"[
            {"id":1,"tp":"Hà Nội","so":10,"addr":{"zip":"100"}},
            {"id":2,"tp":"Hà Nội","so":"20","x":null},
            {"id":3,"tp":"Huế","so":-3.5,"addr":{"zip":"5300"}},
            {"id":4,"tp":null}
        ]"#);
        assert_eq!(p.rows, 4);
        let names: Vec<&str> = p.fields.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["id", "tp", "so", "addr.zip", "x"]);
        let tp = field(&p, "tp");
        assert_eq!((tp.present, tp.missing(4), tp.nulls()), (4, 0, 1));
        assert_eq!(tp.top(), [("Hà Nội", 2), ("Huế", 1), ("null", 1)]);
        assert_eq!(tp.length, Some((3, 6)));
        let so = field(&p, "so");
        assert!(so.mixed_kinds());
        assert_eq!(so.number, Some((-3.5, 10.0)));
        assert_eq!(so.kinds_text(), "số 67%, chuỗi 33%");
        let zip = field(&p, "addr.zip");
        assert_eq!((zip.present, zip.missing(4)), (2, 2));
        let cells = field(&p, "id").cells(4);
        assert_eq!(cells[5..7], ["1".to_string(), "4".to_string()]);
        assert_eq!(cells[8], "4");
    }

    #[test]
    fn high_cardinality_is_marked_approximate() {
        let items: Vec<String> = (0..2000)
            .map(|i| {
                format!(
                    r#"{{"id":{i},"k":"{}"}}"#,
                    if i % 2 == 0 { "A" } else { "B" }
                )
            })
            .collect();
        let p = run(&format!("[{}]", items.join(",")));
        let id = field(&p, "id");
        assert_eq!(id.distinct(), (TRACKED, false));
        assert!(
            id.top().is_empty(),
            "mã định danh: không có giá trị nổi trội"
        );
        assert_eq!(id.cells(p.rows)[8], format!("> {TRACKED}"));
        let k = field(&p, "k");
        assert_eq!(k.top(), [("A", 1000), ("B", 1000)]);
        assert_eq!(k.distinct(), (2, true));
    }

    #[test]
    fn misra_gries_keeps_heavy_hitter_among_noise() {
        let mut c = TopCounter::default();
        for i in 0..10_000 {
            if i % 3 == 0 {
                c.add("hot");
            }
            c.add(&format!("noise{i}"));
        }
        let top = c.top(1);
        assert_eq!(top[0].0, "hot");
        assert!(c.overflowed);
    }

    #[test]
    fn tsv_and_scalars_and_errors() {
        let p = run(r#"[1, 2, "a\tb", [3]]"#);
        let tsv = p.to_tsv();
        assert!(tsv.starts_with("truong\tco\tthieu"));
        assert!(
            tsv.contains("(giá trị)\t4\t0\t0\tsố 50%, chuỗi 25%, mảng 25%"),
            "{tsv}"
        );
        let only_arrays = run("[[1],[2]]");
        assert_eq!(
            only_arrays.fields[0].cells(2)[8],
            "",
            "chỉ có mảng: không đếm giá trị"
        );
        assert!(!tsv.contains("a\tb"));
        let bytes = br#"{"a":1}"#.to_vec();
        let index = StructuralIndex::build(&bytes, &|_| {}, &AtomicBool::new(false)).unwrap();
        let nav = Navigator::new(Arc::new(bytes), Arc::new(index), 2);
        let err = profile(&nav, &nav.root_entry(), &|_| {}, &AtomicBool::new(false));
        assert!(matches!(err, Err(JvError::NotArray { .. })));
        let cancelled = profile(&nav, &nav.root_entry(), &|_| {}, &AtomicBool::new(true));
        assert!(cancelled.is_err());
    }

    #[test]
    fn clip_long_and_control() {
        assert_eq!(clip("abc"), "abc");
        assert_eq!(clip("a\nb"), "a b");
        let long = "x".repeat(VALUE_CHARS + 5);
        assert_eq!(clip(&long).chars().count(), VALUE_CHARS + 1);
    }
}
