//! `Navigator` — duyệt con của container một cách lười, có checkpoint theo trang.
//!
//! Con là container được "nhảy cóc" nhờ `end` trong [`StructuralIndex`] nên
//! duyệt N con tốn O(N) bất kể kích thước con cháu. Không đệ quy.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use crate::error::{JvError, Result};
use crate::index::{Container, ContainerKind, Span, StructuralIndex};
use crate::path::{decode_string, Segment};
use crate::scan::{scalar_end, skip_ws, string_end, value_kind, ValueKind};
use crate::source::ByteSource;

/// Một con của container (hoặc giá trị gốc).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChildEntry {
    /// Thứ tự trong container (0-based).
    pub index: u64,
    /// Span của key gồm cả dấu `"` (chỉ với con của object).
    pub key: Option<Span>,
    /// Span của giá trị `[start, end)`.
    pub value: Span,
    /// Loại giá trị.
    pub kind: ValueKind,
}

impl ChildEntry {
    /// Offset bắt đầu của con: key (nếu có) hoặc value. Dùng làm checkpoint.
    pub fn start(&self) -> u64 {
        self.key.map_or(self.value.start, |k| k.start)
    }

    /// `true` nếu giá trị là object/array.
    pub fn is_container(&self) -> bool {
        matches!(self.kind, ValueKind::Object | ValueKind::Array)
    }
}

/// Duyệt lười dữ liệu JSON đã lập chỉ mục. Sở hữu dữ liệu qua `Arc` nên có thể
/// giữ lâu dài (trong `TreeModel`) và chia sẻ giữa các luồng.
pub struct Navigator {
    src: Arc<dyn ByteSource>,
    index: Arc<StructuralIndex>,
    page: u64,
    checkpoints: Mutex<HashMap<u64, Arc<Vec<u64>>>>,
}

impl Navigator {
    /// Tạo navigator. `page` = số con mỗi trang (tối thiểu 1).
    pub fn new(src: Arc<dyn ByteSource>, index: Arc<StructuralIndex>, page: u64) -> Self {
        Self {
            src,
            index,
            page: page.max(1),
            checkpoints: Mutex::new(HashMap::new()),
        }
    }

    /// Dữ liệu nguồn.
    pub fn bytes(&self) -> &[u8] {
        self.src.bytes()
    }

    /// Chỉ mục cấu trúc.
    pub fn index(&self) -> &StructuralIndex {
        &self.index
    }

    /// Kích thước trang.
    pub fn page(&self) -> u64 {
        self.page
    }

    /// Giá trị gốc dưới dạng `ChildEntry` (index 0, không có key).
    pub fn root_entry(&self) -> ChildEntry {
        let root = self.index.root();
        ChildEntry {
            index: 0,
            key: None,
            value: root.span,
            kind: root.kind,
        }
    }

    /// Container ứng với `entry` (nếu `entry` là object/array).
    pub fn container_of(&self, entry: &ChildEntry) -> Option<&Container> {
        entry
            .is_container()
            .then(|| self.index.container_at(entry.value.start))
            .flatten()
    }

    /// Duyệt mọi con của `c` từ đầu.
    pub fn children(&self, c: &Container) -> ChildIter<'_> {
        self.children_from(c, c.start + 1, 0)
    }

    /// Duyệt con của `c` bắt đầu tại offset `pos` (đầu một con, thường lấy từ
    /// [`Navigator::checkpoints`]), đánh số từ `first_index`.
    pub fn children_from(&self, c: &Container, pos: u64, first_index: u64) -> ChildIter<'_> {
        let containers = self.index.containers();
        ChildIter {
            b: self.bytes(),
            containers,
            cursor: containers.partition_point(|x| x.start < pos),
            is_object: c.kind == ContainerKind::Object,
            pos: usize::try_from(pos).unwrap_or(usize::MAX),
            next_index: first_index,
            after_value: false,
            done: false,
        }
    }

    /// Offset bắt đầu của con thứ `k·page` (k = 0, 1, …); phần tử 0 là `c.start + 1`.
    ///
    /// Container có `child_count > page` được duyệt một lần rồi cache theo `start`.
    pub fn checkpoints(&self, c: &Container) -> Result<Arc<Vec<u64>>> {
        if let Some(cp) = self.cache().get(&c.start) {
            return Ok(Arc::clone(cp));
        }
        let cp = Arc::new(self.build_checkpoints(c)?);
        if c.child_count > self.page {
            self.cache().insert(c.start, Arc::clone(&cp));
        }
        Ok(cp)
    }

    /// Con thứ `n` của `c`, duyệt tối đa `page` con nhờ checkpoint.
    pub fn nth_child(&self, c: &Container, n: u64) -> Result<Option<ChildEntry>> {
        if n >= c.child_count {
            return Ok(None);
        }
        let k = n / self.page;
        // Trang đầu bắt đầu ngay sau dấu mở: không cần lập checkpoint.
        let start = if k == 0 {
            c.start + 1
        } else {
            let cps = self.checkpoints(c)?;
            cps.get(k as usize).copied().unwrap_or(c.start + 1)
        };
        let skip = usize::try_from(n - k * self.page).unwrap_or(usize::MAX);
        self.children_from(c, start, k * self.page)
            .nth(skip)
            .transpose()
    }

    /// Lập sẵn (và cache) checkpoint cho mọi container trên đường từ gốc tới nút
    /// chứa `offset`. Gọi ở luồng nền trước [`crate::TreeModel::reveal`] để luồng
    /// UI không phải duyệt mảng lớn. Mỗi cấp chỉ duyệt tối đa một trang.
    pub fn warm_path(&self, offset: u64) -> Result<()> {
        self.entry_at(offset).map(|_| ())
    }

    /// Nút sâu nhất chứa `offset`: offset trong key → nút của cặp key-value đó; ngoài giá trị
    /// gốc → gốc. Lập (và cache) checkpoint trên đường đi như [`Navigator::warm_path`].
    pub fn entry_at(&self, offset: u64) -> Result<ChildEntry> {
        self.walk_from(self.root_entry(), offset, None, &mut |_| {})
    }

    /// Bộ định vị nhiều offset liên tiếp, kèm đường dẫn (xem [`Locator`]).
    pub fn locator(&self) -> Locator<'_> {
        Locator {
            nav: self,
            stack: Vec::new(),
        }
    }

    /// Đi từ `entry` (phải chứa `offset`) xuống nút sâu nhất chứa `offset`, gọi `step` với
    /// mỗi nút con đi qua. `after`: một con của `entry` nằm trước `offset` — quét tiếp ngay
    /// sau nó thay vì từ checkpoint, nếu nó gần hơn.
    fn walk_from(
        &self,
        mut entry: ChildEntry,
        offset: u64,
        mut after: Option<ChildEntry>,
        step: &mut dyn FnMut(&ChildEntry),
    ) -> Result<ChildEntry> {
        while let Some(c) = self.container_of(&entry).copied() {
            if offset <= c.start || offset >= c.end {
                break;
            }
            let cps = self.checkpoints(&c)?;
            let k = cps.partition_point(|&cp| cp <= offset).saturating_sub(1);
            let from = cps.get(k).copied().unwrap_or(c.start + 1);
            let iter = match after.take().filter(|a| a.value.end >= from) {
                Some(a) => self.children_after(&c, &a),
                None => self.children_from(&c, from, k as u64 * self.page),
            };
            let hit = iter
                .take(usize::try_from(self.page).unwrap_or(usize::MAX))
                .find(|e| e.as_ref().map_or(true, |e| offset < e.value.end))
                .transpose()?;
            match hit {
                Some(e) if e.start() <= offset => {
                    step(&e);
                    entry = e;
                }
                _ => break,
            }
        }
        Ok(entry)
    }

    /// Các con của `c` đứng sau con `prev`.
    fn children_after(&self, c: &Container, prev: &ChildEntry) -> ChildIter<'_> {
        ChildIter {
            after_value: true,
            ..self.children_from(c, prev.value.end, prev.index + 1)
        }
    }

    fn build_checkpoints(&self, c: &Container) -> Result<Vec<u64>> {
        let mut cps = vec![c.start + 1];
        if c.child_count <= self.page {
            return Ok(cps);
        }
        cps.reserve(usize::try_from(c.child_count / self.page).unwrap_or(0));
        for entry in self.children(c) {
            let entry = entry?;
            if entry.index > 0 && entry.index.is_multiple_of(self.page) {
                cps.push(entry.start());
            }
        }
        Ok(cps)
    }

    /// Khoá cache; mutex bị "poison" vẫn dùng tiếp được vì dữ liệu chỉ là cache.
    fn cache(&self) -> MutexGuard<'_, HashMap<u64, Arc<Vec<u64>>>> {
        self.checkpoints
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// Định vị nhiều offset theo thứ tự tăng dần (như khi liệt kê mọi kết quả tìm kiếm) mà không
/// đi lại từ gốc mỗi lần: giữ đường đi lần trước, chỉ lùi về tổ tiên chung rồi quét tiếp từ
/// anh em vừa rời. Nhờ vậy không quét lại anh em đứng trước (chuỗi rất dài, trang 1000 con).
/// Offset lùi lại vẫn đúng, chỉ chậm hơn.
pub struct Locator<'a> {
    nav: &'a Navigator,
    /// Đường đi lần trước, từ con của gốc xuống nút sâu nhất.
    stack: Vec<ChildEntry>,
}

impl Locator<'_> {
    /// Như [`Navigator::entry_at`].
    pub fn locate(&mut self, offset: u64) -> Result<ChildEntry> {
        let mut left = None;
        while let Some(top) = self.stack.last() {
            if top.start() <= offset && offset < top.value.end {
                break;
            }
            left = self.stack.pop();
        }
        let from = self.stack.last().copied();
        let from = from.unwrap_or_else(|| self.nav.root_entry());
        let after = left.filter(|e| e.value.end <= offset);
        let stack = &mut self.stack;
        self.nav
            .walk_from(from, offset, after, &mut |e| stack.push(*e))
    }

    /// Đường dẫn từ gốc tới nút của lần [`Locator::locate`] gần nhất.
    pub fn path(&self) -> Vec<Segment> {
        let bytes = self.nav.bytes();
        let segment = |e: &ChildEntry| match e.key {
            Some(k) => Segment::Key(decode_string(bytes, k)),
            None => Segment::Index(e.index),
        };
        self.stack.iter().map(segment).collect()
    }
}

/// Iterator lười qua các con của một container.
///
/// Gặp lỗi cú pháp → trả `Some(Err(..))` một lần rồi kết thúc.
pub struct ChildIter<'a> {
    b: &'a [u8],
    containers: &'a [Container],
    /// Vị trí trong `containers` không nhỏ hơn container con kế tiếp.
    cursor: usize,
    is_object: bool,
    pos: usize,
    next_index: u64,
    after_value: bool,
    done: bool,
}

impl Iterator for ChildIter<'_> {
    type Item = Result<ChildEntry>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        match self.step() {
            Ok(Some(entry)) => Some(Ok(entry)),
            Ok(None) => {
                self.done = true;
                None
            }
            Err(e) => {
                self.done = true;
                Some(Err(e))
            }
        }
    }
}

impl ChildIter<'_> {
    fn step(&mut self) -> Result<Option<ChildEntry>> {
        let mut p = skip_ws(self.b, self.pos);
        if self.after_value {
            match self.b.get(p) {
                Some(b',') => p = skip_ws(self.b, p + 1),
                Some(b'}' | b']') => return Ok(None),
                _ => return Err(syntax(p, "',' hoặc dấu đóng")),
            }
        } else if self.next_index == 0 && matches!(self.b.get(p), Some(b'}' | b']')) {
            return Ok(None); // container rỗng
        }
        let key = if self.is_object {
            let (key, value_pos) = self.read_key(p)?;
            p = value_pos;
            Some(key)
        } else {
            None
        };
        let (kind, value) = self.read_value(p)?;
        self.pos = value.end as usize;
        self.after_value = true;
        let entry = ChildEntry {
            index: self.next_index,
            key,
            value,
            kind,
        };
        self.next_index += 1;
        Ok(Some(entry))
    }

    /// Đọc `"key"` `:` → (span key, vị trí đầu value).
    fn read_key(&self, p: usize) -> Result<(Span, usize)> {
        if self.b.get(p) != Some(&b'"') {
            return Err(syntax(p, "key dạng chuỗi"));
        }
        let end = string_end(self.b, p)?;
        let colon = skip_ws(self.b, end);
        if self.b.get(colon) != Some(&b':') {
            return Err(syntax(colon, "':'"));
        }
        Ok((span(p, end), skip_ws(self.b, colon + 1)))
    }

    fn read_value(&mut self, p: usize) -> Result<(ValueKind, Span)> {
        let kind = self
            .b
            .get(p)
            .copied()
            .and_then(value_kind)
            .ok_or_else(|| syntax(p, "giá trị JSON"))?;
        let end = match kind {
            ValueKind::Object | ValueKind::Array => self.container_end(p)?,
            ValueKind::String => string_end(self.b, p)?,
            ValueKind::Bool | ValueKind::Null => literal_end(self.b, p)?,
            ValueKind::Number => scalar_end(self.b, p),
        };
        Ok((kind, span(p, end)))
    }

    /// `end` của container bắt đầu tại `p`: tìm kiểu galloping từ `cursor`
    /// (container con kế tiếp luôn nằm sau con trước đó trong danh sách).
    fn container_end(&mut self, p: usize) -> Result<usize> {
        let target = p as u64;
        let tail = self.containers.get(self.cursor..).unwrap_or_default();
        let mut bound = 1;
        while bound < tail.len() && tail[bound].start < target {
            bound *= 2;
        }
        let window = &tail[..tail.len().min(bound + 1)];
        let i = window
            .binary_search_by_key(&target, |c| c.start)
            .map_err(|_| syntax(p, "container đã lập chỉ mục"))?;
        self.cursor += i + 1;
        Ok(tail[i].end as usize)
    }
}

/// `true`/`false`/`null` phải khớp đúng từ khoá.
fn literal_end(b: &[u8], p: usize) -> Result<usize> {
    let end = scalar_end(b, p);
    match &b[p..end] {
        b"true" | b"false" | b"null" => Ok(end),
        _ => Err(syntax(p, "true/false/null")),
    }
}

fn span(start: usize, end: usize) -> Span {
    Span {
        start: start as u64,
        end: end as u64,
    }
}

fn syntax(offset: usize, expected: &'static str) -> JvError {
    JvError::Syntax {
        offset: offset as u64,
        expected,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    fn nav_with_page(s: &str, page: u64) -> Navigator {
        let bytes = s.as_bytes().to_vec();
        let index = StructuralIndex::build(&bytes, &|_| {}, &AtomicBool::new(false)).unwrap();
        Navigator::new(Arc::new(bytes), Arc::new(index), page)
    }

    fn nav(s: &str) -> Navigator {
        nav_with_page(s, 1000)
    }

    #[test]
    fn warm_path_caches_checkpoints_along_the_path() {
        let body: Vec<String> = (0..50).map(|i| format!("[{i},{{\"k\":{i}}}]")).collect();
        let s = format!("{{\"a\":[{}]}}", body.join(","));
        let n = nav_with_page(&s, 4);
        let target = s.find("\"k\":37").unwrap() as u64;
        n.warm_path(target).unwrap();
        let cached: Vec<u64> = n.cache().keys().copied().collect();
        let outer = n.index().containers()[1]; // mảng "a" (50 con > page)
        assert_eq!(cached, vec![outer.start], "chỉ container lớn được cache");
        n.warm_path(u64::MAX).unwrap(); // ngoài file: không lỗi
    }

    #[test]
    fn locator_matches_fresh_walk_in_any_order() {
        let s = r#"{"big":"xxxxxxxxxx","a":[1,{"k":[true,"v"]},[[]],2,3,4],"b":{"c":null}} "#;
        let n = nav_with_page(s, 2);
        let mut loc = n.locator();
        let forward = 0..s.len() as u64;
        let backward = (0..s.len() as u64).rev();
        for off in forward.chain(backward).chain([30, 5, 44, 12, 50, 47]) {
            let mut fresh = n.locator();
            let expected = (fresh.locate(off).unwrap(), fresh.path());
            assert_eq!(n.entry_at(off).unwrap(), expected.0, "offset {off}");
            let got = loc.locate(off).unwrap();
            assert_eq!((got, loc.path()), expected, "offset {off}");
        }
        loc.locate(s.find("\"v\"").unwrap() as u64).unwrap();
        let path = crate::path::format_path(&loc.path());
        assert_eq!(path, "$.a[1].k[1]");
    }

    fn root_container(n: &Navigator) -> Container {
        *n.container_of(&n.root_entry()).expect("gốc là container")
    }

    /// (key thô, value thô) của mọi con của gốc.
    fn kids(s: &str) -> Vec<(Option<String>, String)> {
        let n = nav(s);
        let c = root_container(&n);
        let text = |sp: Span| s[sp.start as usize..sp.end as usize].to_string();
        n.children(&c)
            .map(|e| e.unwrap())
            .map(|e| (e.key.map(text), text(e.value)))
            .collect()
    }

    fn first_error(s: &str) -> JvError {
        let n = nav(s);
        let c = root_container(&n);
        n.children(&c)
            .find_map(|e| e.err())
            .unwrap_or_else(|| panic!("{s}: phải lỗi"))
    }

    #[test]
    fn array_children() {
        let got = kids(r#"[ 1 , "a,]" ,{"x":[1]},[], true,null , -2.5e3 ]"#);
        let values: Vec<_> = got.iter().map(|(_, v)| v.as_str()).collect();
        assert_eq!(
            values,
            [
                r#"1"#,
                r#""a,]""#,
                r#"{"x":[1]}"#,
                "[]",
                "true",
                "null",
                "-2.5e3"
            ]
        );
        assert!(got.iter().all(|(k, _)| k.is_none()));
    }

    #[test]
    fn object_children_have_keys() {
        let got = kids("{ \"a\" : 1,\n\"b\\\"\":{\"c\":[]} , \"\":\"\" }");
        assert_eq!(
            got,
            vec![
                (Some(r#""a""#.into()), "1".into()),
                (Some(r#""b\"""#.into()), r#"{"c":[]}"#.into()),
                (Some(r#""""#.into()), r#""""#.into()),
            ]
        );
    }

    #[test]
    fn empty_containers_have_no_children() {
        assert!(kids("[]").is_empty());
        assert!(kids("{ \n }").is_empty());
    }

    #[test]
    fn indices_and_kinds() {
        let n = nav(r#"[{},[],"s",1,true,null]"#);
        let c = root_container(&n);
        let entries: Vec<_> = n.children(&c).map(|e| e.unwrap()).collect();
        let kinds: Vec<_> = entries.iter().map(|e| e.kind).collect();
        use ValueKind::*;
        assert_eq!(kinds, [Object, Array, String, Number, Bool, Null]);
        assert!(entries.iter().enumerate().all(|(i, e)| e.index == i as u64));
    }

    #[test]
    fn syntax_errors_are_local_and_carry_offset() {
        let cases = [
            (r#"{"a" 1}"#, 5),   // thiếu ':'
            ("[1 2]", 3),        // thiếu ','
            ("[1,]", 3),         // dấu phẩy thừa
            (r#"{"a":tru}"#, 5), // từ khoá sai
            ("{1:2}", 1),        // key không phải chuỗi
            ("[,1]", 1),         // thiếu giá trị
        ];
        for (s, off) in cases {
            let e = first_error(s);
            assert!(matches!(e, JvError::Syntax { .. }), "{s}: {e}");
            assert_eq!(e.offset(), Some(off), "{s}: {e}");
        }
    }

    #[test]
    fn error_stops_iteration() {
        let n = nav("[1 2, 3]");
        let c = root_container(&n);
        let results: Vec<_> = n.children(&c).collect();
        assert_eq!(results.len(), 2);
        assert!(results[0].is_ok() && results[1].is_err());
    }

    #[test]
    fn checkpoints_mark_every_page() {
        let s = format!(
            "[{}]",
            (0..25)
                .map(|i| i.to_string())
                .collect::<Vec<_>>()
                .join(", ")
        );
        let n = nav_with_page(&s, 10);
        let c = root_container(&n);
        let cps = n.checkpoints(&c).unwrap();
        assert_eq!(cps.len(), 3);
        assert_eq!(cps[0], 1);
        assert_eq!(&s[cps[1] as usize..cps[1] as usize + 2], "10");
        assert_eq!(&s[cps[2] as usize..cps[2] as usize + 2], "20");
        assert!(
            Arc::ptr_eq(&cps, &n.checkpoints(&c).unwrap()),
            "phải lấy từ cache"
        );
    }

    #[test]
    fn object_checkpoints_point_at_keys() {
        let s = format!(
            "{{{}}}",
            (0..5)
                .map(|i| format!("\"k{i}\": {i}"))
                .collect::<Vec<_>>()
                .join(", ")
        );
        let n = nav_with_page(&s, 2);
        let c = root_container(&n);
        let cps = n.checkpoints(&c).unwrap();
        assert_eq!(cps.len(), 3);
        assert_eq!(&s[cps[2] as usize..cps[2] as usize + 4], "\"k4\"");
    }

    #[test]
    fn nth_child_matches_full_iteration() {
        let s = format!(
            "[{}]",
            (0..37)
                .map(|i| format!("[{i},{{\"v\":{i}}}]"))
                .collect::<Vec<_>>()
                .join(",")
        );
        let n = nav_with_page(&s, 5);
        let c = root_container(&n);
        let all: Vec<_> = n.children(&c).map(|e| e.unwrap()).collect();
        for (i, want) in all.iter().enumerate() {
            assert_eq!(n.nth_child(&c, i as u64).unwrap().as_ref(), Some(want));
        }
        assert_eq!(n.nth_child(&c, 37).unwrap(), None);
    }

    #[test]
    fn scalar_root_has_no_container() {
        let n = nav(" 42 ");
        assert_eq!(n.root_entry().kind, ValueKind::Number);
        assert!(n.container_of(&n.root_entry()).is_none());
    }

    #[test]
    fn deep_nesting_100k_navigates_iteratively() {
        const DEPTH: usize = 100_000;
        let s = format!("{}\"đáy\"{}", "[".repeat(DEPTH), "]".repeat(DEPTH));
        let n = nav(&s);
        let mut entry = n.root_entry();
        for _ in 0..DEPTH {
            let c = *n.container_of(&entry).unwrap();
            let mut it = n.children(&c);
            entry = it.next().unwrap().unwrap();
            assert!(it.next().is_none());
        }
        assert_eq!(entry.kind, ValueKind::String);
    }
}
