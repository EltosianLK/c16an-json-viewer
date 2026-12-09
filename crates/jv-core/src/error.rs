//! Kiểu lỗi chung của `jv-core`.

use std::path::PathBuf;

/// Mọi lỗi của lõi. Lỗi liên quan dữ liệu luôn kèm `offset` byte
/// (tính tương đối với `FileSource::bytes()`, tức là sau BOM).
#[derive(Debug, thiserror::Error)]
pub enum JvError {
    /// Không mở / ánh xạ được file.
    #[error("không đọc được file {path}: {source}")]
    Io {
        /// Đường dẫn file gây lỗi.
        path: PathBuf,
        /// Lỗi I/O gốc.
        #[source]
        source: std::io::Error,
    },

    /// File 0 byte (hoặc chỉ có BOM).
    #[error("file rỗng")]
    EmptyFile,

    /// File chỉ chứa whitespace, không có giá trị gốc.
    #[error("không có giá trị JSON gốc")]
    NoRootValue,

    /// Chuỗi mở bằng `"` tại `offset` nhưng không có `"` đóng.
    #[error("chuỗi không có dấu đóng, bắt đầu tại offset {offset}")]
    UnterminatedString {
        /// Offset dấu `"` mở.
        offset: u64,
    },

    /// Gặp `}`/`]` khi không có container nào đang mở.
    #[error("dấu đóng thừa tại offset {offset}")]
    UnexpectedClose {
        /// Offset dấu đóng.
        offset: u64,
    },

    /// Dấu đóng không khớp loại với dấu mở (`{` … `]`).
    #[error("dấu đóng không khớp tại offset {offset}")]
    MismatchedBracket {
        /// Offset dấu đóng sai.
        offset: u64,
    },

    /// Container mở tại `offset` không bao giờ được đóng.
    #[error("container mở tại offset {offset} chưa được đóng")]
    Unclosed {
        /// Offset dấu mở.
        offset: u64,
    },

    /// Có dữ liệu không phải whitespace sau giá trị gốc.
    #[error("dữ liệu thừa sau giá trị gốc tại offset {offset}")]
    TrailingData {
        /// Offset byte thừa đầu tiên.
        offset: u64,
    },

    /// Cú pháp sai cục bộ (phát hiện khi duyệt nút).
    #[error("lỗi cú pháp tại offset {offset}: cần {expected}")]
    Syntax {
        /// Offset byte gây lỗi.
        offset: u64,
        /// Mô tả thứ được mong đợi.
        expected: &'static str,
    },

    /// Vi phạm ngữ pháp JSON (RFC 8259) phát hiện khi kiểm tra chặt chẽ.
    #[error("JSON không hợp lệ tại offset {offset}: {reason}")]
    Invalid {
        /// Offset byte gây lỗi.
        offset: u64,
        /// Mô tả lỗi.
        reason: &'static str,
    },

    /// Không ghi được dữ liệu đầu ra (đĩa đầy, mất quyền ghi…).
    #[error("không ghi được dữ liệu đầu ra: {source}")]
    Output {
        /// Lỗi I/O gốc.
        #[source]
        source: std::io::Error,
    },

    /// File đầu ra trùng file đầu vào (đang được đọc bằng mmap).
    #[error("file đầu ra trùng file đầu vào: {path}")]
    SameFile {
        /// Đường dẫn bị trùng.
        path: PathBuf,
    },

    /// Thao tác sửa không thực hiện được (ví dụ xoá nút gốc, dữ liệu đã đổi).
    #[error("không sửa được: {reason}")]
    EditRefused {
        /// Lý do.
        reason: &'static str,
    },

    /// Tác vụ bị người dùng huỷ.
    #[error("đã huỷ")]
    Cancelled,

    /// Biểu thức đường dẫn (`$.a[0]`) sai cú pháp.
    #[error("đường dẫn sai tại ký tự thứ {position}: {reason}")]
    InvalidPath {
        /// Vị trí byte trong chuỗi đường dẫn.
        position: usize,
        /// Mô tả lỗi.
        reason: &'static str,
    },

    /// Đường dẫn hợp lệ nhưng không tồn tại trong dữ liệu.
    #[error("không tìm thấy: {path}")]
    PathNotFound {
        /// Tiền tố đường dẫn tới đoạn không tìm thấy (gồm đoạn đó).
        path: String,
    },

    /// Bảng chỉ dựng được từ mảng.
    #[error("cần một mảng để xem dạng bảng, nhưng giá trị là {kind}")]
    NotArray {
        /// Loại giá trị thực tế (`object`, `chuỗi`…).
        kind: &'static str,
    },
}

impl JvError {
    /// Offset byte liên quan (nếu lỗi gắn với dữ liệu).
    pub fn offset(&self) -> Option<u64> {
        match self {
            Self::UnterminatedString { offset }
            | Self::UnexpectedClose { offset }
            | Self::MismatchedBracket { offset }
            | Self::Unclosed { offset }
            | Self::TrailingData { offset }
            | Self::Syntax { offset, .. }
            | Self::Invalid { offset, .. } => Some(*offset),
            Self::Io { .. }
            | Self::EmptyFile
            | Self::NoRootValue
            | Self::Output { .. }
            | Self::SameFile { .. }
            | Self::EditRefused { .. }
            | Self::Cancelled
            | Self::InvalidPath { .. }
            | Self::PathNotFound { .. }
            | Self::NotArray { .. } => None,
        }
    }
}

/// Alias tiện dụng cho `Result<T, JvError>`.
pub type Result<T> = std::result::Result<T, JvError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offset_is_exposed_for_data_errors() {
        assert_eq!(JvError::TrailingData { offset: 7 }.offset(), Some(7));
        assert_eq!(JvError::EmptyFile.offset(), None);
    }

    #[test]
    fn message_contains_offset() {
        let msg = JvError::UnterminatedString { offset: 42 }.to_string();
        assert!(msg.contains("42"), "{msg}");
    }
}
