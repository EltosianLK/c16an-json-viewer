//! Trạng thái một file đang mở: cây, nút đang chọn, cache chi tiết, logic điều hướng.
//!
//! Không phụ thuộc egui → test được bằng unit test thường.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use jv_core::preview::Detail;
use jv_core::{ByteSource, Config, NodeId, Result, StructuralIndex, TreeModel};

/// File đã mở và lập chỉ mục xong.
pub struct Document {
    path: PathBuf,
    len: u64,
    container_count: usize,
    tree: TreeModel,
    selected: NodeId,
    /// Dòng cần cuộn tới ở frame kế tiếp (sau điều hướng phím / reveal).
    scroll_to: Option<usize>,
    detail: Option<(NodeId, Detail)>,
}

impl Document {
    /// Tạo document; gốc được bung sẵn nếu là container.
    pub fn new(
        path: PathBuf,
        src: Arc<dyn ByteSource>,
        index: StructuralIndex,
        cfg: Config,
    ) -> Result<Self> {
        let len = src.bytes().len() as u64;
        let container_count = index.container_count();
        let mut tree = TreeModel::with_config(Arc::new(index), src, cfg);
        tree.expand(TreeModel::ROOT)?;
        Ok(Self {
            path,
            len,
            container_count,
            tree,
            selected: TreeModel::ROOT,
            scroll_to: None,
            detail: None,
        })
    }

    /// Đường dẫn file.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Kích thước file (byte, sau BOM).
    pub fn len(&self) -> u64 {
        self.len
    }

    /// Số container trong file.
    pub fn container_count(&self) -> usize {
        self.container_count
    }

    /// Cây (chỉ đọc).
    pub fn tree(&self) -> &TreeModel {
        &self.tree
    }

    /// Các dòng đang hiển thị.
    pub fn rows(&mut self) -> &[NodeId] {
        self.tree.visible_rows()
    }

    /// Nút đang chọn.
    pub fn selected(&self) -> NodeId {
        self.selected
    }

    /// Chọn nút (không cuộn).
    pub fn select(&mut self, id: NodeId) {
        self.selected = id;
    }

    /// Lấy (và xoá) yêu cầu cuộn tới dòng.
    pub fn take_scroll_target(&mut self) -> Option<usize> {
        self.scroll_to.take()
    }

    /// Bung/thu nút (click mũi tên). Thu gọn tổ tiên của nút đang chọn → chọn nút đó.
    pub fn toggle(&mut self, id: NodeId) -> Result<()> {
        self.tree.toggle(id)?;
        if !self.tree.row(id).expanded && self.is_ancestor(id, self.selected) {
            self.selected = id;
        }
        Ok(())
    }

    /// ↑/↓: dời lựa chọn `delta` dòng (chặn ở hai đầu).
    pub fn move_by(&mut self, delta: isize) {
        let rows = self.tree.visible_rows();
        let Some(pos) = rows.iter().position(|&id| id == self.selected) else {
            self.select_row(0);
            return;
        };
        let target = pos
            .saturating_add_signed(delta)
            .min(rows.len().saturating_sub(1));
        self.select_row(target);
    }

    /// →/Enter: bung nút đang chọn; đã bung → chuyển xuống con đầu tiên.
    pub fn expand_selected(&mut self) -> Result<()> {
        let row = self.tree.row(self.selected);
        if row.expanded {
            self.move_by(1);
        } else if row.expandable {
            self.tree.expand(self.selected)?;
            self.scroll_to_selected();
        }
        Ok(())
    }

    /// ←: thu gọn nút đang chọn; đã thu (hoặc là lá) → nhảy về cha.
    pub fn collapse_selected(&mut self) {
        if self.tree.row(self.selected).expanded {
            self.tree.collapse(self.selected);
        } else if let Some(parent) = self.tree.parent(self.selected) {
            self.selected = parent;
        }
        self.scroll_to_selected();
    }

    /// Bung cây tới offset (kết quả tìm kiếm), chọn và cuộn tới nút đó.
    pub fn reveal(&mut self, offset: u64) -> Result<NodeId> {
        let id = self.tree.reveal(offset)?;
        self.selected = id;
        self.scroll_to_selected();
        Ok(id)
    }

    /// Thu gọn gốc, chọn và cuộn về gốc (nút con giữ trạng thái bung cho lần bung sau).
    pub fn collapse_all(&mut self) {
        self.tree.collapse(TreeModel::ROOT);
        self.select_row(0);
    }

    /// JSONPath của nút đang chọn.
    pub fn selected_path(&self) -> String {
        self.tree.path_of(self.selected)
    }

    /// Byte raw của giá trị đang chọn (`None` với nút nhóm).
    pub fn selected_raw(&self) -> Option<&[u8]> {
        let entry = self.tree.entry(self.selected)?;
        let bytes = self.tree.navigator().bytes();
        Some(&bytes[entry.value.start as usize..entry.value.end as usize])
    }

    /// Offset bắt đầu tìm kiếm "từ vị trí hiện tại": đầu nút đang chọn.
    pub fn selected_offset(&self) -> u64 {
        self.tree.entry(self.selected).map_or(0, |e| e.start())
    }

    /// Chi tiết của nút đang chọn (tính một lần cho mỗi lựa chọn).
    pub fn detail(&mut self) -> Option<&Detail> {
        if self.detail.as_ref().map(|(id, _)| *id) != Some(self.selected) {
            let detail = self.tree.detail(self.selected)?;
            self.detail = Some((self.selected, detail));
        }
        self.detail.as_ref().map(|(_, d)| d)
    }

    fn select_row(&mut self, row: usize) {
        if let Some(&id) = self.tree.visible_rows().get(row) {
            self.selected = id;
            self.scroll_to = Some(row);
        }
    }

    fn scroll_to_selected(&mut self) {
        let selected = self.selected;
        self.scroll_to = self
            .tree
            .visible_rows()
            .iter()
            .position(|&id| id == selected);
    }

    /// `true` nếu `ancestor` là tổ tiên thật sự của `node` (lặp theo `parent`).
    fn is_ancestor(&self, ancestor: NodeId, node: NodeId) -> bool {
        let mut cur = self.tree.parent(node);
        while let Some(id) = cur {
            if id == ancestor {
                return true;
            }
            cur = self.tree.parent(id);
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    pub(crate) fn doc(s: &str) -> Document {
        let bytes = s.as_bytes().to_vec();
        let index = StructuralIndex::build(&bytes, &|_| {}, &AtomicBool::new(false)).unwrap();
        Document::new("x.json".into(), Arc::new(bytes), index, Config::default()).unwrap()
    }

    fn label(d: &Document) -> String {
        d.tree().row(d.selected()).label
    }

    #[test]
    fn root_is_expanded_and_selected() {
        let mut d = doc(r#"{"a":1,"b":[2]}"#);
        assert_eq!(d.rows().len(), 3);
        assert_eq!(label(&d), "$");
        assert_eq!(d.container_count(), 2);
    }

    #[test]
    fn keyboard_navigation() {
        let mut d = doc(r#"{"a":1,"b":[2,3]}"#);
        d.move_by(1);
        assert_eq!(label(&d), "a");
        d.move_by(1);
        assert_eq!(label(&d), "b");
        d.expand_selected().unwrap(); // bung b
        assert_eq!(d.rows().len(), 5);
        d.expand_selected().unwrap(); // đã bung → xuống [0]
        assert_eq!(label(&d), "[0]");
        assert_eq!(d.selected_path(), "$.b[0]");
        d.collapse_selected(); // lá → về cha
        assert_eq!(label(&d), "b");
        d.collapse_selected(); // thu b
        assert_eq!(d.rows().len(), 3);
        d.move_by(100);
        assert_eq!(label(&d), "b", "chặn ở cuối");
        d.move_by(-100);
        assert_eq!(label(&d), "$", "chặn ở đầu");
        assert_eq!(d.take_scroll_target(), Some(0));
        assert_eq!(d.take_scroll_target(), None);
    }

    #[test]
    fn collapsing_ancestor_moves_selection_up() {
        let mut d = doc(r#"{"a":{"b":1}}"#);
        let a = d.rows()[1];
        d.toggle(a).unwrap();
        let b = d.rows()[2];
        d.select(b);
        d.toggle(a).unwrap();
        assert_eq!(d.selected(), a);
    }

    #[test]
    fn reveal_selects_and_scrolls() {
        let s = r#"{"x":[1,2,{"needle":true}]}"#;
        let mut d = doc(s);
        let id = d.reveal(s.find("true").unwrap() as u64).unwrap();
        assert_eq!(d.selected(), id);
        assert_eq!(d.selected_path(), "$.x[2].needle");
        assert_eq!(d.selected_raw(), Some(&b"true"[..]));
        assert_eq!(d.take_scroll_target(), Some(5));
    }

    #[test]
    fn detail_is_cached_per_selection() {
        let mut d = doc(r#"{"a":[1]}"#);
        d.move_by(1);
        assert_eq!(d.detail().unwrap().text, "[\n  1\n]");
        assert_eq!(d.selected_offset(), 1);
    }
}
