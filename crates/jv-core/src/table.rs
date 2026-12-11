//! Xem một mảng dạng bảng và xuất CSV.
//!
//! Mỗi phần tử là một dòng. Cột là hợp các khoá của [`SAMPLE_ROWS`] phần tử đầu theo thứ tự
//! gặp; object lồng được làm phẳng thành `addr.city` (tối đa [`MAX_DEPTH`] cấp), mảng và
//! object sâu hơn nằm nguyên trong một ô. Phần tử không phải object (số, chuỗi, mảng) nằm
//! trong cột [`VALUE_COLUMN`]. Khoá chỉ xuất hiện sau mẫu thì không có cột: số phần tử đã
//! lấy mẫu có trong [`Table::sampled`] để giao diện ghi rõ.
//!
//! Duyệt bằng [`Navigator`] (không đệ quy, không nạp cả mảng vào RAM); CSV ghi dạng luồng.

use std::borrow::Cow;
use std::collections::HashMap;
use std::io::Write;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::error::{JvError, Result};
use crate::index::{Container, ContainerKind, Span};
use crate::navigator::{ChildEntry, Navigator};
use crate::output::write_atomically;
use crate::path::decode_string;
use crate::preview::cell_preview;
use crate::scan::ValueKind;

/// Số phần tử đầu dùng để suy ra cột.
pub const SAMPLE_ROWS: u64 = 1000;
/// Số cấp object lồng được làm phẳng thành cột (`a.b.c`).
pub const MAX_DEPTH: usize = 4;
/// Số cột tối đa (khoá động như mã khách hàng làm khoá sẽ sinh vô số cột).
pub const MAX_COLUMNS: usize = 1000;
/// Tên cột chứa phần tử không phải object.
pub const VALUE_COLUMN: &str = "(giá trị)";
/// Số dòng tối đa của một trang tính Excel (gồm dòng tiêu đề).
pub const EXCEL_MAX_ROWS: u64 = 1_048_576;

/// Bảng dựng từ một mảng.
#[derive(Debug, Clone)]
pub struct Table {
    array: Container,
    columns: Vec<String>,
    lookup: HashMap<String, usize>,
    sampled: u64,
    /// Có khoá bị bỏ vì vượt [`MAX_COLUMNS`].
    capped: bool,
}

/// Một ô của bảng.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell {
    /// Loại giá trị; `None` = phần tử không có khoá này.
    pub kind: Option<ValueKind>,
    /// Nội dung hiển thị (rỗng nếu không có).
    pub text: String,
}

impl Table {
    /// Bảng cho mảng `entry`; suy ra cột từ [`SAMPLE_ROWS`] phần tử đầu.
    pub fn new(nav: &Navigator, entry: &ChildEntry) -> Result<Self> {
        let array = array_of(nav, entry)?;
        let mut table = Self {
            array,
            columns: Vec::new(),
            lookup: HashMap::new(),
            sampled: 0,
            capped: false,
        };
        for child in nav.children(&array).take(SAMPLE_ROWS as usize) {
            flatten(nav, &child?, &mut |name, _| {
                table.add_column(name);
                Ok(())
            })?;
            table.sampled += 1;
        }
        Ok(table)
    }

    fn add_column(&mut self, name: &str) {
        if self.lookup.contains_key(name) {
            return;
        }
        if self.columns.len() == MAX_COLUMNS {
            self.capped = true;
            return;
        }
        self.lookup.insert(name.to_string(), self.columns.len());
        self.columns.push(name.to_string());
    }

    /// Tên các cột.
    pub fn columns(&self) -> &[String] {
        &self.columns
    }

    /// Số dòng (số phần tử của mảng).
    pub fn rows(&self) -> u64 {
        self.array.child_count
    }

    /// Số phần tử đầu đã dùng để suy ra cột.
    pub fn sampled(&self) -> u64 {
        self.sampled
    }

    /// Có khoá bị bỏ vì vượt [`MAX_COLUMNS`] cột.
    pub fn capped(&self) -> bool {
        self.capped
    }

    /// Offset dấu `[` của mảng.
    pub fn start(&self) -> u64 {
        self.array.start
    }

    /// Kích thước mảng (byte): mốc 100% của tiến độ [`Table::write_csv`].
    pub fn byte_len(&self) -> u64 {
        self.array.span().len()
    }

    /// Các phần tử thứ `range` kèm ô xem trước (mỗi ô tối đa `max_chars` ký tự). Định vị
    /// phần tử đầu bằng checkpoint rồi duyệt tiếp tuần tự.
    pub fn rows_range(
        &self,
        nav: &Navigator,
        range: Range<u64>,
        max_chars: usize,
    ) -> Result<Vec<(ChildEntry, Vec<Cell>)>> {
        let Some(first) = nav.nth_child(&self.array, range.start)? else {
            return Ok(Vec::new());
        };
        let count = usize::try_from(range.end.saturating_sub(range.start)).unwrap_or(usize::MAX);
        let mut rows = Vec::with_capacity(count.min(1024));
        for entry in nav
            .children_from(&self.array, first.start(), first.index)
            .take(count)
        {
            let entry = entry?;
            let mut cells = vec![Cell::EMPTY; self.columns.len()];
            self.fill(nav, &entry, &mut |col, value| {
                if cells[col].kind.is_none() {
                    cells[col] = Cell {
                        kind: Some(value.kind),
                        text: cell_preview(nav, value, max_chars),
                    };
                }
            })?;
            rows.push((entry, cells));
        }
        Ok(rows)
    }

    /// Gọi `put(cột, giá trị)` cho mỗi ô có dữ liệu của phần tử `entry`. Khoá trùng gọi
    /// nhiều lần cho cùng cột: bên gọi giữ lần đầu.
    fn fill(
        &self,
        nav: &Navigator,
        entry: &ChildEntry,
        put: &mut dyn FnMut(usize, &ChildEntry),
    ) -> Result<()> {
        flatten(nav, entry, &mut |name, value| {
            if let Some(&col) = self.lookup.get(name) {
                put(col, value);
            }
            Ok(())
        })
    }

    /// Ghi cả bảng dạng CSV (UTF-8 có BOM để Excel đọc đúng tiếng Việt, dấu phẩy, xuống dòng
    /// CRLF, RFC 4180). Gọi `progress(byte đã duyệt trong mảng)` định kỳ. Trả số dòng dữ liệu.
    pub fn write_csv(
        &self,
        nav: &Navigator,
        w: &mut dyn Write,
        progress: &dyn Fn(u64),
        cancel: &AtomicBool,
    ) -> Result<u64> {
        let out = |e| JvError::Output { source: e };
        w.write_all(b"\xEF\xBB\xBF").map_err(out)?;
        let header = self.columns.iter().map(|c| Cow::Borrowed(column_label(c)));
        write_record(w, header).map_err(out)?;
        let mut cells: Vec<Option<Cow<str>>> = vec![None; self.columns.len()];
        let mut rows = 0u64;
        for child in nav.children(&self.array) {
            let child = child?;
            if rows.is_multiple_of(CHECK_EVERY) {
                if cancel.load(Ordering::Relaxed) {
                    return Err(JvError::Cancelled);
                }
                progress(child.value.start - self.array.start);
            }
            cells.iter_mut().for_each(|c| *c = None);
            self.fill(nav, &child, &mut |col, value| {
                cells[col].get_or_insert_with(|| full_text(nav.bytes(), value));
            })?;
            let fields = cells
                .iter()
                .map(|c| Cow::Borrowed(c.as_deref().unwrap_or("")));
            write_record(w, fields).map_err(out)?;
            rows += 1;
        }
        progress(self.byte_len());
        Ok(rows)
    }
}

/// Tên file CSV mặc định: cạnh file gốc, đổi đuôi thành `.csv`.
pub fn csv_path(input: &Path) -> PathBuf {
    input.with_extension("csv")
}

/// Ghi `table` ra file `out` (qua file tạm `.part`, xem [`write_atomically`]). Trả số dòng.
pub fn csv_to_file(
    nav: &Navigator,
    table: &Table,
    out: &Path,
    progress: &dyn Fn(u64),
    cancel: &AtomicBool,
) -> Result<u64> {
    write_atomically(out, |w| table.write_csv(nav, w, progress, cancel))
}

/// Tên cột để hiển thị: cột [`VALUE_COLUMN`] theo ngôn ngữ hiện tại, cột khác giữ nguyên.
pub fn column_label(name: &str) -> &str {
    if name == VALUE_COLUMN {
        crate::i18n::t(VALUE_COLUMN)
    } else {
        name
    }
}

/// Cảnh báo cho người dùng về bảng sắp xuất (thiếu cột, vượt giới hạn Excel), mỗi ý một dòng.
pub fn warnings(table: &Table) -> Vec<String> {
    let mut out = Vec::new();
    if table.rows() > table.sampled() {
        out.push(crate::tr!(
            "Cột lấy từ {0} phần tử đầu; khoá chỉ có ở phần tử sau không được xuất.",
            crate::preview::group_digits(table.sampled())
        ));
    }
    if table.capped() {
        out.push(crate::tr!("Chỉ giữ {0} cột đầu tiên.", MAX_COLUMNS));
    }
    if table.rows() >= EXCEL_MAX_ROWS {
        out.push(crate::tr!(
            "Excel chỉ mở được {0} dòng đầu.",
            crate::preview::group_digits(EXCEL_MAX_ROWS - 1)
        ));
    }
    out
}

impl Cell {
    const EMPTY: Cell = Cell {
        kind: None,
        text: String::new(),
    };
}

/// Số dòng giữa hai lần kiểm tra huỷ / báo tiến độ khi ghi CSV.
pub(crate) const CHECK_EVERY: u64 = 4096;

/// Nội dung đầy đủ của một ô CSV: chuỗi đã decode, `null` → rỗng, còn lại nguyên văn.
fn full_text<'a>(bytes: &'a [u8], value: &ChildEntry) -> Cow<'a, str> {
    match value.kind {
        ValueKind::String => unquote(bytes, value.value),
        ValueKind::Null => Cow::Borrowed(""),
        _ => String::from_utf8_lossy(span_bytes(bytes, value.value)),
    }
}

pub(crate) fn span_bytes(bytes: &[u8], span: Span) -> &[u8] {
    &bytes[span.start as usize..span.end as usize]
}

/// Một dòng CSV: trường chứa `,` `"` CR hoặc LF được bọc trong `"` (nhân đôi `"` bên trong).
fn write_record<'a>(
    w: &mut dyn Write,
    fields: impl Iterator<Item = Cow<'a, str>>,
) -> std::io::Result<()> {
    for (i, field) in fields.enumerate() {
        if i > 0 {
            w.write_all(b",")?;
        }
        if field.contains([',', '"', '\r', '\n']) {
            w.write_all(b"\"")?;
            w.write_all(field.replace('"', "\"\"").as_bytes())?;
            w.write_all(b"\"")?;
        } else {
            w.write_all(field.as_bytes())?;
        }
    }
    w.write_all(b"\r\n")
}

/// Gọi `visit(tên cột, giá trị)` cho từng ô của phần tử `element` theo thứ tự trong file.
/// Object (khác rỗng) được làm phẳng tới [`MAX_DEPTH`] cấp bằng ngăn xếp, không đệ quy.
pub(crate) fn flatten(
    nav: &Navigator,
    element: &ChildEntry,
    visit: &mut dyn FnMut(&str, &ChildEntry) -> Result<()>,
) -> Result<()> {
    let Some(root) = object_of(nav, element) else {
        return visit(VALUE_COLUMN, element);
    };
    let bytes = nav.bytes();
    let mut name = String::new();
    // Mỗi tầng: bộ duyệt con và độ dài tiền tố tên cột của tầng đó.
    let mut stack = vec![(nav.children(root), 0usize)];
    loop {
        let Some((children, base)) = stack.last_mut() else {
            return Ok(());
        };
        let base = *base;
        let Some(child) = children.next().transpose()? else {
            stack.pop();
            continue;
        };
        name.truncate(base);
        if base > 0 {
            name.push('.');
        }
        if let Some(key) = child.key {
            name.push_str(&unquote(bytes, key));
        }
        match object_of(nav, &child).filter(|_| stack.len() < MAX_DEPTH) {
            Some(c) => stack.push((nav.children(c), name.len())),
            None => visit(&name, &child)?,
        }
    }
}

/// Container của `entry` nếu là object khác rỗng.
fn object_of<'a>(nav: &'a Navigator, entry: &ChildEntry) -> Option<&'a Container> {
    nav.container_of(entry)
        .filter(|c| c.kind == ContainerKind::Object && c.child_count > 0)
}

/// Nội dung khoá / chuỗi JSON (span gồm `"`), chỉ cấp phát khi có escape.
pub(crate) fn unquote(bytes: &[u8], key: Span) -> Cow<'_, str> {
    let raw = span_bytes(bytes, key);
    let inner = raw.get(1..raw.len().saturating_sub(1)).unwrap_or_default();
    match std::str::from_utf8(inner) {
        Ok(s) if !inner.contains(&b'\\') => Cow::Borrowed(s),
        _ => Cow::Owned(decode_string(bytes, key)),
    }
}

/// Container của mảng `entry`; không phải mảng → [`JvError::NotArray`].
pub(crate) fn array_of(nav: &Navigator, entry: &ChildEntry) -> Result<Container> {
    nav.container_of(entry)
        .filter(|c| c.kind == ContainerKind::Array)
        .copied()
        .ok_or(JvError::NotArray {
            kind: kind_name(entry.kind),
        })
}

/// Tên loại giá trị (khoá tiếng Việt; dịch bằng [`crate::i18n::t`] lúc hiển thị).
pub(crate) fn kind_name(kind: ValueKind) -> &'static str {
    match kind {
        ValueKind::Object => "object",
        ValueKind::Array => "mảng",
        ValueKind::String => "chuỗi",
        ValueKind::Number => "số",
        ValueKind::Bool => "true/false",
        ValueKind::Null => "null",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::StructuralIndex;
    use std::sync::Arc;

    fn nav(json: &str) -> Navigator {
        let bytes = json.as_bytes().to_vec();
        let index = StructuralIndex::build(&bytes, &|_| {}, &AtomicBool::new(false)).unwrap();
        Navigator::new(Arc::new(bytes), Arc::new(index), 2)
    }

    fn csv(json: &str) -> String {
        let nav = nav(json);
        let table = Table::new(&nav, &nav.root_entry()).unwrap();
        let mut out = Vec::new();
        let rows = table
            .write_csv(&nav, &mut out, &|_| {}, &AtomicBool::new(false))
            .unwrap();
        assert_eq!(rows, table.rows());
        let text = String::from_utf8(out).unwrap();
        text.strip_prefix('\u{FEFF}').unwrap().replace("\r\n", "\n")
    }

    #[test]
    fn columns_are_union_in_first_seen_order_with_nested_flattened() {
        let j = r#"[
            {"id":1,"ten":"Hà Nội","addr":{"city":"HN","geo":{"lat":21}}},
            {"id":2,"extra":true,"addr":{"city":"ĐN"}},
            {"id":3,"tags":[1,2],"addr":{}}
        ]"#;
        let n = nav(j);
        let t = Table::new(&n, &n.root_entry()).unwrap();
        assert_eq!(
            t.columns(),
            [
                "id",
                "ten",
                "addr.city",
                "addr.geo.lat",
                "extra",
                "tags",
                "addr"
            ]
        );
        assert_eq!((t.rows(), t.sampled()), (3, 3));
        let rows = t.rows_range(&n, 1..9, 10).unwrap();
        assert_eq!(rows.len(), 2);
        let (entry, cells) = &rows[1];
        assert_eq!(entry.index, 2);
        let texts: Vec<&str> = cells.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(texts, ["3", "", "", "", "", "[1,2]", "{}"]);
        assert_eq!(cells[1].kind, None);
        assert_eq!(cells[0].kind, Some(ValueKind::Number));
        assert!(t.rows_range(&n, 3..5, 10).unwrap().is_empty());
    }

    #[test]
    fn csv_quotes_escapes_and_nulls() {
        let j = r#"[{"a":"x,y","b":"say \"hi\"","c":null,"d":"line\nbreak"},{"a":"Đà Nẵng","e":[1, {"k":2}]}]"#;
        assert_eq!(
            csv(j),
            "a,b,c,d,e\n\"x,y\",\"say \"\"hi\"\"\",,\"line\nbreak\",\nĐà Nẵng,,,,\"[1, {\"\"k\"\":2}]\"\n"
        );
    }

    #[test]
    fn scalars_and_deep_objects() {
        assert_eq!(csv(r#"[1,"a",{"x":1}]"#), "(giá trị),x\n1,\na,\n,1\n");
        assert_eq!(
            csv(r#"[{"a":{"b":{"c":{"d":{"e":1}}}}}]"#),
            "a.b.c.d\n\"{\"\"e\"\":1}\"\n"
        );
        assert_eq!(csv("[]"), "\n");
        // Khoá có escape và khoá trùng (lấy lần đầu).
        assert_eq!(csv(r#"[{"ké":1,"k":2,"k":3}]"#), "ké,k\n1,2\n");
    }

    #[test]
    fn rejects_non_array_and_caps_columns() {
        let n = nav(r#"{"a":1}"#);
        let err = Table::new(&n, &n.root_entry()).unwrap_err();
        assert!(err.to_string().contains("object"), "{err}");
        let wide: Vec<String> = (0..MAX_COLUMNS + 5)
            .map(|i| format!("\"k{i}\":{i}"))
            .collect();
        let n = nav(&format!("[{{{}}}]", wide.join(",")));
        let t = Table::new(&n, &n.root_entry()).unwrap();
        assert_eq!(t.columns().len(), MAX_COLUMNS);
        assert!(t.capped());
    }

    #[test]
    fn sample_limits_columns_and_csv_cancels() {
        let mut items: Vec<String> = (0..SAMPLE_ROWS).map(|i| format!("{{\"a\":{i}}}")).collect();
        items.push(r#"{"a":0,"late":1}"#.into());
        let n = nav(&format!("[{}]", items.join(",")));
        let t = Table::new(&n, &n.root_entry()).unwrap();
        assert_eq!(t.columns(), ["a"], "khoá xuất hiện sau mẫu không có cột");
        assert_eq!((t.sampled(), t.rows()), (SAMPLE_ROWS, SAMPLE_ROWS + 1));
        let result = t.write_csv(&n, &mut Vec::new(), &|_| {}, &AtomicBool::new(true));
        assert!(matches!(result, Err(JvError::Cancelled)));
    }
}
