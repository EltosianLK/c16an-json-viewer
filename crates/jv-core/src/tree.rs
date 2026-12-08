//! `TreeModel` — cây hiển thị độc lập UI: arena nút, nhóm dải, danh sách dòng hiển thị.
//!
//! Container có nhiều hơn `page` con được chia thành nút nhóm `[0 … 999]`,
//! `[1000 … 1999]`… lồng nhiều cấp (mỗi nút tối đa `page` con). Mọi thao tác
//! đều lặp, không đệ quy.

use std::sync::Arc;

use crate::error::{JvError, Result};
use crate::index::{Container, StructuralIndex};
use crate::navigator::{ChildEntry, Navigator};
use crate::path::{decode_string, format_path, Segment};
use crate::preview::{self, Detail};
use crate::scan::ValueKind;
use crate::source::ByteSource;
use crate::Config;

/// Kích thước trang nhỏ nhất của cây (xem [`TreeModel::with_config`]).
pub const MIN_PAGE: u64 = 2;

/// Định danh nút trong arena (chỉ hợp lệ với `TreeModel` đã cấp nó).
pub type NodeId = usize;

/// Loại nút.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    /// Một giá trị JSON thật.
    Value {
        /// Vị trí giá trị (và key) trong file.
        entry: ChildEntry,
    },
    /// Nhóm dải con `[from, from + len)` của container bắt đầu tại `container_start`.
    Group {
        /// Offset dấu mở của container chứa dải.
        container_start: u64,
        /// Chỉ số con đầu tiên.
        from: u64,
        /// Số con trong dải.
        len: u64,
    },
}

/// Một nút trong arena.
#[derive(Debug, Clone)]
pub struct TreeNode {
    kind: NodeKind,
    parent: Option<NodeId>,
    depth: u32,
    expanded: bool,
    children: Option<Vec<NodeId>>,
}

/// Loại dòng để GUI chọn màu/biểu tượng.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowKind {
    /// Giá trị JSON.
    Value(ValueKind),
    /// Nút nhóm dải.
    Group,
}

/// Dữ liệu hiển thị một dòng.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowView {
    /// `$`, key đã decode, `[12]` hoặc `[0 … 999]`.
    pub label: String,
    /// Xem trước giá trị (rỗng với nhóm).
    pub preview: String,
    /// Loại dòng.
    pub kind: RowKind,
    /// Độ sâu thụt lề (gốc = 0).
    pub depth: u32,
    /// Có thể bung không.
    pub expandable: bool,
    /// Đang bung.
    pub expanded: bool,
}

/// Cây hiển thị của một file đã lập chỉ mục.
///
/// # Panics
/// Các phương thức nhận `NodeId` panic nếu id không do chính model này cấp
/// (lỗi lập trình, không phải lỗi dữ liệu — dữ liệu hỏng luôn trả `JvError`).
pub struct TreeModel {
    nav: Arc<Navigator>,
    cfg: Config,
    nodes: Vec<TreeNode>,
    rows: Vec<NodeId>,
    dirty: bool,
}

impl TreeModel {
    /// Nút gốc (`$`), luôn tồn tại.
    pub const ROOT: NodeId = 0;

    /// Tạo cây với [`Config::default`] và kích thước trang `page`. Gốc ở trạng thái thu gọn.
    pub fn new(index: Arc<StructuralIndex>, src: Arc<dyn ByteSource>, page: u64) -> Self {
        Self::with_config(
            index,
            src,
            Config {
                page,
                ..Config::default()
            },
        )
    }

    /// Tạo cây với cấu hình đầy đủ. `cfg.page` nhỏ hơn [`MIN_PAGE`] được nâng lên.
    pub fn with_config(index: Arc<StructuralIndex>, src: Arc<dyn ByteSource>, cfg: Config) -> Self {
        // Nhóm dải chỉ thu nhỏ được khi page ≥ 2 (page 1 → vòng tính bước không dừng).
        let cfg = Config {
            page: cfg.page.max(MIN_PAGE),
            ..cfg
        };
        let nav = Arc::new(Navigator::new(src, index, cfg.page));
        let root = TreeNode {
            kind: NodeKind::Value {
                entry: nav.root_entry(),
            },
            parent: None,
            depth: 0,
            expanded: false,
            children: None,
        };
        Self {
            nav,
            cfg,
            nodes: vec![root],
            rows: Vec::new(),
            dirty: true,
        }
    }

    /// Navigator dùng chung (cho search/reveal, CLI).
    pub fn navigator(&self) -> &Navigator {
        &self.nav
    }

    /// Navigator dạng `Arc` để dùng ở luồng nền (cache checkpoint dùng chung với cây).
    pub fn shared_navigator(&self) -> Arc<Navigator> {
        Arc::clone(&self.nav)
    }

    /// Số nút đã tạo (≈ RAM của cây).
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    /// Bung nếu đang thu gọn, thu gọn nếu đang bung.
    pub fn toggle(&mut self, id: NodeId) -> Result<()> {
        if self.nodes[id].expanded {
            self.collapse(id);
            Ok(())
        } else {
            self.expand(id)
        }
    }

    /// Bung nút (nạp con lần đầu). Không bung được → không làm gì.
    /// Lỗi cú pháp khi nạp con → trả lỗi, nút giữ nguyên trạng thái.
    pub fn expand(&mut self, id: NodeId) -> Result<()> {
        if self.nodes[id].expanded || !self.is_expandable(id) {
            return Ok(());
        }
        if self.nodes[id].children.is_none() {
            let kinds = self.load_children(id)?;
            self.attach_children(id, kinds);
        }
        self.nodes[id].expanded = true;
        self.dirty = true;
        Ok(())
    }

    /// Thu gọn nút; giữ `children` đã nạp để bung lại tức thì.
    pub fn collapse(&mut self, id: NodeId) {
        if self.nodes[id].expanded {
            self.nodes[id].expanded = false;
            self.dirty = true;
        }
    }

    /// Nút cha (kể cả nút nhóm); gốc → `None`.
    pub fn parent(&self, id: NodeId) -> Option<NodeId> {
        self.nodes[id].parent
    }

    /// Các con đã nạp (nếu có).
    pub fn children(&self, id: NodeId) -> Option<&[NodeId]> {
        self.nodes[id].children.as_deref()
    }

    /// Loại nút.
    pub fn kind(&self, id: NodeId) -> NodeKind {
        self.nodes[id].kind
    }

    /// `ChildEntry` của nút giá trị (`None` với nút nhóm).
    pub fn entry(&self, id: NodeId) -> Option<&ChildEntry> {
        match &self.nodes[id].kind {
            NodeKind::Value { entry } => Some(entry),
            NodeKind::Group { .. } => None,
        }
    }

    /// Nút đang bung.
    pub fn is_expanded(&self, id: NodeId) -> bool {
        self.nodes[id].expanded
    }

    /// Các dòng đang hiển thị theo thứ tự (DFS lặp qua nút đã bung), có cache.
    pub fn visible_rows(&mut self) -> &[NodeId] {
        if self.dirty {
            self.rows.clear();
            let mut stack = vec![Self::ROOT];
            while let Some(id) = stack.pop() {
                self.rows.push(id);
                let node = &self.nodes[id];
                if let (true, Some(children)) = (node.expanded, &node.children) {
                    stack.extend(children.iter().rev());
                }
            }
            self.dirty = false;
        }
        &self.rows
    }

    /// Dữ liệu hiển thị của một dòng.
    pub fn row(&self, id: NodeId) -> RowView {
        let node = &self.nodes[id];
        let (label, preview, kind) = match &node.kind {
            NodeKind::Value { entry } => (
                self.value_label(id, entry),
                preview::preview(&self.nav, entry, self.cfg.preview_chars),
                RowKind::Value(entry.kind),
            ),
            NodeKind::Group { from, len, .. } => (
                format!("[{from} … {}]", from + len - 1),
                String::new(),
                RowKind::Group,
            ),
        };
        RowView {
            label,
            preview,
            kind,
            depth: node.depth,
            expandable: self.is_expandable(id),
            expanded: node.expanded,
        }
    }

    /// JSONPath của nút (nút nhóm → đường dẫn của container chứa nó).
    pub fn path_of(&self, id: NodeId) -> String {
        format_path(&self.segments_of(id))
    }

    /// Các đoạn đường dẫn từ gốc tới nút (bỏ qua nút nhóm).
    pub fn segments_of(&self, id: NodeId) -> Vec<Segment> {
        let mut segments = Vec::new();
        let mut cur = Some(id);
        while let Some(node_id) = cur {
            if let (Some(entry), Some(_)) = (self.entry(node_id), self.nodes[node_id].parent) {
                segments.push(match entry.key {
                    Some(k) => Segment::Key(decode_string(self.nav.bytes(), k)),
                    None => Segment::Index(entry.index),
                });
            }
            cur = self.nodes[node_id].parent;
        }
        segments.reverse();
        segments
    }

    /// Nội dung chi tiết của nút giá trị (`None` với nút nhóm).
    pub fn detail(&self, id: NodeId) -> Option<Detail> {
        self.entry(id)
            .map(|e| preview::detail(self.nav.bytes(), e.value, &self.cfg))
    }

    /// Bung cây tới nút **nhỏ nhất** chứa `offset` và trả về nút đó (lặp, không đệ quy).
    ///
    /// - Offset trong key, đúng dấu mở, hoặc trong giá trị vô hướng → nút của giá trị đó.
    /// - Offset trên `,`, `:`, whitespace hoặc dấu đóng của container → nút container.
    /// - Offset ngoài giá trị gốc (whitespace đầu/cuối file) → gốc.
    pub fn reveal(&mut self, offset: u64) -> Result<NodeId> {
        let mut cur = Self::ROOT;
        loop {
            let Some(entry) = self.entry(cur).copied() else {
                return Ok(cur);
            };
            let inside = offset > entry.value.start && offset < entry.value.end;
            let Some(c) = self.nav.container_of(&entry).copied() else {
                return Ok(cur);
            };
            if !inside {
                return Ok(cur);
            }
            let page_node = self.descend_to_page(cur, &c, offset)?;
            match self.child_containing(page_node, offset) {
                Some(child) => cur = child,
                None => return Ok(cur),
            }
        }
    }

    /// Bung `node` (container `c`) và các nhóm cần thiết, trả nút có con là các
    /// giá trị thật thuộc trang chứa `offset` (xác định bằng checkpoint).
    fn descend_to_page(&mut self, node: NodeId, c: &Container, offset: u64) -> Result<NodeId> {
        self.expand(node)?;
        if c.child_count <= self.nav.page() {
            return Ok(node);
        }
        let cps = self.nav.checkpoints(c)?;
        let page_index = cps.partition_point(|&cp| cp <= offset).saturating_sub(1) as u64;
        let wanted = page_index * self.nav.page();
        let mut cur = node;
        loop {
            self.expand(cur)?;
            let children = self.children(cur).unwrap_or_default();
            let pos = children.partition_point(|&id| match self.nodes[id].kind {
                NodeKind::Group { from, .. } => from <= wanted,
                NodeKind::Value { .. } => true,
            });
            match children.get(pos.saturating_sub(1)) {
                Some(&id) if matches!(self.nodes[id].kind, NodeKind::Group { .. }) => cur = id,
                _ => return Ok(cur),
            }
        }
    }

    /// Con (giá trị thật) của `parent` có span `[key/value start, value end)` chứa `offset`.
    fn child_containing(&self, parent: NodeId, offset: u64) -> Option<NodeId> {
        let children = self.children(parent)?;
        let start_of = |id: NodeId| self.entry(id).map_or(u64::MAX, ChildEntry::start);
        let pos = children.partition_point(|&id| start_of(id) <= offset);
        let id = *children.get(pos.checked_sub(1)?)?;
        let entry = self.entry(id)?;
        (offset < entry.value.end).then_some(id)
    }

    fn is_expandable(&self, id: NodeId) -> bool {
        match &self.nodes[id].kind {
            NodeKind::Value { entry } => self
                .nav
                .container_of(entry)
                .is_some_and(|c| c.child_count > 0),
            NodeKind::Group { .. } => true,
        }
    }

    fn value_label(&self, id: NodeId, entry: &ChildEntry) -> String {
        match (entry.key, self.nodes[id].parent) {
            (_, None) => "$".to_string(),
            (Some(k), _) => decode_string(self.nav.bytes(), k),
            (None, _) => format!("[{}]", entry.index),
        }
    }

    /// Tính danh sách nút con (chưa gắn vào arena).
    fn load_children(&self, id: NodeId) -> Result<Vec<NodeKind>> {
        match self.nodes[id].kind {
            NodeKind::Value { entry } => {
                let c = *self
                    .nav
                    .container_of(&entry)
                    .ok_or_else(|| not_container(&entry))?;
                self.range_children(&c, 0, c.child_count)
            }
            NodeKind::Group {
                container_start,
                from,
                len,
            } => {
                let c = *self
                    .nav
                    .index()
                    .container_at(container_start)
                    .ok_or(JvError::Syntax {
                        offset: container_start,
                        expected: "container",
                    })?;
                self.range_children(&c, from, len)
            }
        }
    }

    /// Con của dải `[from, from+len)`: ≤ `page` → giá trị thật; ngược lại → các nhóm
    /// với bước `step` = lũy thừa nhỏ nhất của `page` sao cho số nhóm ≤ `page`.
    fn range_children(&self, c: &Container, from: u64, len: u64) -> Result<Vec<NodeKind>> {
        let page = self.nav.page();
        if len <= page {
            return self.leaf_children(c, from, len);
        }
        let mut step = page;
        while len > step.saturating_mul(page) {
            step = step.saturating_mul(page);
        }
        let groups = (0..len.div_ceil(step)).map(|j| NodeKind::Group {
            container_start: c.start,
            from: from + j * step,
            len: step.min(len - j * step),
        });
        Ok(groups.collect())
    }

    fn leaf_children(&self, c: &Container, from: u64, len: u64) -> Result<Vec<NodeKind>> {
        let start = if from == 0 {
            c.start + 1
        } else {
            let cps = self.nav.checkpoints(c)?;
            let k = usize::try_from(from / self.nav.page()).unwrap_or(usize::MAX);
            *cps.get(k).ok_or(JvError::Syntax {
                offset: c.start,
                expected: "checkpoint",
            })?
        };
        let take = usize::try_from(len).unwrap_or(usize::MAX);
        let mut iter = self.nav.children_from(c, start, from);
        let kinds = iter
            .by_ref()
            .take(take)
            .map(|e| e.map(|entry| NodeKind::Value { entry }))
            .collect::<Result<Vec<_>>>()?;
        if from + len == c.child_count {
            // Trang cuối: phải gặp đúng dấu đóng, nếu không cú pháp sai (vd `[1 2]`
            // được index đếm là 1 con) sẽ bị che mất.
            match iter.next() {
                None => {}
                Some(Err(e)) => return Err(e),
                Some(Ok(extra)) => {
                    return Err(JvError::Syntax {
                        offset: extra.start(),
                        expected: "dấu đóng",
                    })
                }
            }
        }
        Ok(kinds)
    }

    fn attach_children(&mut self, id: NodeId, kinds: Vec<NodeKind>) {
        let depth = self.nodes[id].depth + 1;
        let first = self.nodes.len();
        self.nodes.extend(kinds.into_iter().map(|kind| TreeNode {
            kind,
            parent: Some(id),
            depth,
            expanded: false,
            children: None,
        }));
        self.nodes[id].children = Some((first..self.nodes.len()).collect());
    }
}

fn not_container(entry: &ChildEntry) -> JvError {
    JvError::Syntax {
        offset: entry.value.start,
        expected: "object/array",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    fn model(s: &str, page: u64) -> TreeModel {
        let bytes = s.as_bytes().to_vec();
        let index = StructuralIndex::build(&bytes, &|_| {}, &AtomicBool::new(false)).unwrap();
        TreeModel::new(Arc::new(index), Arc::new(bytes), page)
    }

    fn array_of(n: u64) -> String {
        let body: Vec<String> = (0..n).map(|i| i.to_string()).collect();
        format!("[{}]", body.join(","))
    }

    fn labels(m: &TreeModel, ids: &[NodeId]) -> Vec<String> {
        ids.iter().map(|&id| m.row(id).label).collect()
    }

    fn kids(m: &TreeModel, id: NodeId) -> Vec<NodeId> {
        m.children(id).unwrap().to_vec()
    }

    #[test]
    fn grouping_thresholds_999_1000_1001() {
        for (n, want) in [(999, 999), (1000, 1000)] {
            let mut m = model(&array_of(n), 1000);
            m.expand(TreeModel::ROOT).unwrap();
            let k = kids(&m, TreeModel::ROOT);
            assert_eq!(k.len(), want);
            assert!(k
                .iter()
                .all(|&id| matches!(m.kind(id), NodeKind::Value { .. })));
            assert_eq!(m.row(*k.last().unwrap()).label, format!("[{}]", n - 1));
        }
        let mut m = model(&array_of(1001), 1000);
        m.expand(TreeModel::ROOT).unwrap();
        let k = kids(&m, TreeModel::ROOT);
        assert_eq!(labels(&m, &k), ["[0 … 999]", "[1000 … 1000]"]);
        m.expand(k[1]).unwrap();
        let last = kids(&m, k[1]);
        assert_eq!(labels(&m, &last), ["[1000]"]);
        assert_eq!(m.row(last[0]).preview, "1000");
    }

    #[test]
    fn grouping_million_plus_one_is_nested() {
        let mut m = model(&array_of(1_000_001), 1000);
        m.expand(TreeModel::ROOT).unwrap();
        let top = kids(&m, TreeModel::ROOT);
        assert_eq!(labels(&m, &top), ["[0 … 999999]", "[1000000 … 1000000]"]);

        m.expand(top[0]).unwrap();
        let mid = kids(&m, top[0]);
        assert_eq!(mid.len(), 1000);
        assert_eq!(m.row(mid[1]).label, "[1000 … 1999]");
        assert_eq!(m.row(mid[999]).label, "[999000 … 999999]");

        m.expand(mid[1]).unwrap();
        let leaf = kids(&m, mid[1]);
        assert_eq!(leaf.len(), 1000);
        assert_eq!(m.row(leaf[0]).label, "[1000]");
        assert_eq!(m.row(leaf[0]).preview, "1000");
        assert_eq!(m.row(leaf[999]).preview, "1999");
        assert_eq!(m.path_of(leaf[5]), "$[1005]");

        m.expand(top[1]).unwrap();
        assert_eq!(m.row(kids(&m, top[1])[0]).preview, "1000000");
    }

    #[test]
    fn three_level_grouping_with_small_page() {
        // page 3, 30 phần tử: số nhóm phải ≤ 3 → bước 27 → [0 … 26],[27 … 29];
        // bung [0 … 26] → bước 9; bung [18 … 26] → bước 3.
        let mut m = model(&array_of(30), 3);
        m.expand(TreeModel::ROOT).unwrap();
        let top = kids(&m, TreeModel::ROOT);
        assert_eq!(labels(&m, &top), ["[0 … 26]", "[27 … 29]"]);
        m.expand(top[0]).unwrap();
        let mid = kids(&m, top[0]);
        assert_eq!(labels(&m, &mid), ["[0 … 8]", "[9 … 17]", "[18 … 26]"]);
        m.expand(mid[2]).unwrap();
        let low = kids(&m, mid[2]);
        assert_eq!(labels(&m, &low), ["[18 … 20]", "[21 … 23]", "[24 … 26]"]);
        m.expand(low[2]).unwrap();
        let leaf = kids(&m, low[2]);
        let previews: Vec<_> = leaf.iter().map(|&id| m.row(id).preview).collect();
        assert_eq!(previews, ["24", "25", "26"]);
    }

    #[test]
    fn object_rows_and_groups_use_keys() {
        let mut m = model(r#"{"a":1,"x y":{"k":[true]},"c":"s","d":null}"#, 3);
        m.expand(TreeModel::ROOT).unwrap();
        let top = kids(&m, TreeModel::ROOT);
        assert_eq!(labels(&m, &top), ["[0 … 2]", "[3 … 3]"]);
        m.expand(top[0]).unwrap();
        let leaf = kids(&m, top[0]);
        assert_eq!(labels(&m, &leaf), ["a", "x y", "c"]);
        assert_eq!(m.path_of(leaf[1]), "$['x y']");
        assert_eq!(m.row(leaf[1]).preview, "{1}");
        m.expand(leaf[1]).unwrap();
        let k = kids(&m, leaf[1])[0];
        m.expand(k).unwrap();
        let t = kids(&m, k)[0];
        assert_eq!(m.path_of(t), "$['x y'].k[0]");
        assert_eq!(m.row(t).kind, RowKind::Value(ValueKind::Bool));
        assert_eq!(m.path_of(top[0]), "$", "nhóm → đường dẫn container");
    }

    #[test]
    fn visible_rows_follow_expansion_and_keep_children_on_collapse() {
        let mut m = model(r#"{"a":[1,2],"b":{}}"#, 1000);
        assert_eq!(m.visible_rows(), [TreeModel::ROOT]);
        m.toggle(TreeModel::ROOT).unwrap();
        let rows = m.visible_rows().to_vec();
        assert_eq!(labels(&m, &rows), ["$", "a", "b"]);
        m.toggle(rows[1]).unwrap();
        let rows = m.visible_rows().to_vec();
        assert_eq!(labels(&m, &rows), ["$", "a", "[0]", "[1]", "b"]);
        assert_eq!(m.row(rows[2]).depth, 2);

        let before = m.node_count();
        m.toggle(TreeModel::ROOT).unwrap();
        assert_eq!(m.visible_rows().len(), 1);
        m.toggle(TreeModel::ROOT).unwrap();
        assert_eq!(m.visible_rows().len(), 5, "bung lại giữ trạng thái con");
        assert_eq!(m.node_count(), before, "không nạp lại");
    }

    #[test]
    fn non_expandable_nodes() {
        let mut m = model(r#"{"e":[],"s":"x"}"#, 1000);
        m.expand(TreeModel::ROOT).unwrap();
        for id in kids(&m, TreeModel::ROOT) {
            assert!(!m.row(id).expandable);
            m.toggle(id).unwrap();
            assert!(!m.row(id).expanded);
        }
        let mut scalar = model("42", 1000);
        assert!(!scalar.row(TreeModel::ROOT).expandable);
        scalar.toggle(TreeModel::ROOT).unwrap();
        assert_eq!(scalar.visible_rows().len(), 1);
        assert_eq!(scalar.row(TreeModel::ROOT).preview, "42");
        assert_eq!(scalar.path_of(TreeModel::ROOT), "$");
    }

    #[test]
    fn syntax_error_on_expand_is_reported_and_node_stays_collapsed() {
        let mut m = model(r#"{"a":[1 2]}"#, 1000);
        m.expand(TreeModel::ROOT).unwrap();
        let a = kids(&m, TreeModel::ROOT)[0];
        let err = m.toggle(a).unwrap_err();
        assert_eq!(err.offset(), Some(8));
        assert!(!m.row(a).expanded);
        assert!(m.children(a).is_none());
    }

    #[test]
    fn syntax_error_in_last_page_is_detected() {
        let mut m = model("[0,1,2,3 4]", 2);
        m.expand(TreeModel::ROOT).unwrap();
        let groups = kids(&m, TreeModel::ROOT);
        m.expand(groups[0]).unwrap();
        let err = m.expand(groups[1]).unwrap_err();
        assert_eq!(err.offset(), Some(9));
    }

    /// Span hiển thị của nút: `[key/value start, value end)`; nhóm → container.
    fn node_span(m: &TreeModel, id: NodeId) -> (u64, u64) {
        match m.kind(id) {
            NodeKind::Value { entry } => (entry.start(), entry.value.end),
            NodeKind::Group {
                container_start, ..
            } => {
                let c = m.navigator().index().container_at(container_start).unwrap();
                (c.start, c.end)
            }
        }
    }

    #[test]
    fn reveal_every_offset_small_doc() {
        let s = r#" {"a": [1, {"b": "x,]"}, []], "c": {"d": null}, "e": 3} "#;
        for page in [2, 3, 1000] {
            let mut m = model(s, page);
            for off in 0..s.len() as u64 {
                let id = m.reveal(off).unwrap();
                let (start, end) = node_span(&m, id);
                if id != TreeModel::ROOT {
                    assert!(
                        start <= off && off < end,
                        "page {page} off {off}: {}",
                        m.path_of(id)
                    );
                }
                assert!(m.visible_rows().contains(&id), "nút phải hiển thị");
            }
        }
    }

    #[test]
    fn reveal_examples() {
        let s = r#"{"a":[10,{"b":"hello"}],"k":1}"#;
        let mut m = model(s, 1000);
        let at = |needle: &str| s.find(needle).unwrap() as u64;
        let cases = [
            (at("hello") + 2, "$.a[1].b"),
            (at("\"b\""), "$.a[1].b"), // trong key
            (at("10") + 1, "$.a[0]"),
            (at("{\"b"), "$.a[1]"), // đúng dấu mở
            (at(",{"), "$.a"),      // dấu phẩy giữa các con
            (at("]"), "$.a"),       // dấu đóng
            (at("1}"), "$.k"),
            (0, "$"),
        ];
        for (off, want) in cases {
            let id = m.reveal(off).unwrap();
            assert_eq!(m.path_of(id), want, "offset {off}");
        }
    }

    #[test]
    fn reveal_through_nested_groups() {
        let s = array_of(1_000_001);
        let mut m = model(&s, 1000);
        let off = s.find(",765432,").unwrap() as u64 + 3;
        let id = m.reveal(off).unwrap();
        assert_eq!(m.path_of(id), "$[765432]");
        assert_eq!(m.row(id).preview, "765432");
        let rows = m.visible_rows().to_vec();
        assert!(rows.contains(&id));
        // gốc + 2 nhóm cấp 1 + 1000 nhóm cấp 2 + 1000 phần tử.
        assert_eq!(rows.len(), 1 + 2 + 1000 + 1000);
    }

    #[test]
    fn reveal_deep_100k() {
        const DEPTH: usize = 100_000;
        let s = format!("{}\"x\"{}", "[".repeat(DEPTH), "]".repeat(DEPTH));
        let mut m = model(&s, 1000);
        let id = m.reveal(DEPTH as u64 + 1).unwrap();
        assert_eq!(m.row(id).depth, DEPTH as u32);
        assert_eq!(m.row(id).kind, RowKind::Value(ValueKind::String));
    }

    #[test]
    fn deep_nesting_100k_expand_rows_and_path() {
        const DEPTH: usize = 100_000;
        let mut m = model(
            &format!("{}0{}", "[".repeat(DEPTH), "]".repeat(DEPTH)),
            1000,
        );
        let mut id = TreeModel::ROOT;
        for _ in 0..DEPTH {
            m.expand(id).unwrap();
            id = kids(&m, id)[0];
        }
        assert_eq!(m.visible_rows().len(), DEPTH + 1);
        assert_eq!(m.row(id).depth, DEPTH as u32);
        assert_eq!(m.path_of(id), format!("${}", "[0]".repeat(DEPTH)));
    }

    #[test]
    fn detail_of_value_and_group() {
        let mut m = model(r#"{"a":[1,2,3]}"#, 1); // page 1 → nâng lên MIN_PAGE = 2
        m.expand(TreeModel::ROOT).unwrap();
        let a = kids(&m, TreeModel::ROOT)[0];
        assert_eq!(m.detail(a).unwrap().text, "[\n  1,\n  2,\n  3\n]");
        m.expand(a).unwrap();
        let groups = kids(&m, a);
        assert_eq!(labels(&m, &groups), ["[0 … 1]", "[2 … 2]"]);
        assert!(m.detail(groups[0]).is_none());
    }
}
