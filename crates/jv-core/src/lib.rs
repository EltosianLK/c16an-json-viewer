//! `jv-core` — lõi của JSON viewer cho file rất lớn.
//!
//! Không phụ thuộc UI. Các module được bổ sung theo milestone trong spec.

#![warn(missing_docs)]

pub mod archive;
pub mod edit;
pub mod error;
pub mod format;
pub mod i18n;
pub mod index;
pub mod location;
pub mod matcher;
pub mod navigator;
pub mod output;
pub mod path;
pub mod preview;
mod progress;
pub mod scan;
pub mod search;
pub mod source;
pub mod stats;
pub mod table;
mod token;
pub mod tree;

pub use error::{JvError, Result};
pub use index::{Container, ContainerKind, RootValue, Span, StructuralIndex};
pub use navigator::{ChildEntry, ChildIter, Locator, Navigator};
pub use path::Segment;
pub use scan::ValueKind;
pub use source::{ByteSource, FileSource};
pub use tree::{NodeId, NodeKind, RowKind, RowView, TreeModel};

/// Hằng số cấu hình gom một chỗ (Convention over Configuration: mặc định hợp lý).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// Số phần tử tối đa mỗi trang / nhóm dải (`[0 … 999]`).
    pub page: u64,
    /// Số ký tự tối đa của chuỗi xem trước trên một dòng cây.
    pub preview_chars: usize,
    /// Giá trị ≤ ngưỡng này (byte) được pretty-print đầy đủ ở panel chi tiết.
    pub detail_max_bytes: u64,
    /// Số byte raw hiển thị khi giá trị vượt `detail_max_bytes`.
    pub detail_raw_bytes: u64,
    /// Chu kỳ (byte) gọi callback tiến độ / kiểm tra huỷ khi lập chỉ mục.
    pub progress_interval: u64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            page: 1000,
            preview_chars: 120,
            detail_max_bytes: 1 << 20,
            detail_raw_bytes: 64 << 10,
            progress_interval: 64 << 20,
        }
    }
}
