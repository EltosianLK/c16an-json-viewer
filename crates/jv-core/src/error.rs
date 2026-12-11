//! Kiểu lỗi chung của `jv-core`.

use std::fmt;
use std::path::PathBuf;

use crate::i18n::t;
use crate::tr;

/// Mọi lỗi của lõi. Lỗi liên quan dữ liệu luôn kèm `offset` byte
/// (tính tương đối với `FileSource::bytes()`, tức là sau BOM).
#[derive(Debug)]
pub enum JvError {
    /// Không mở / ánh xạ được file.
    Io {
        /// Đường dẫn file gây lỗi.
        path: PathBuf,
        /// Lỗi I/O gốc.
        source: std::io::Error,
    },

    /// File 0 byte (hoặc chỉ có BOM).
    EmptyFile,

    /// File chỉ chứa whitespace, không có giá trị gốc.
    NoRootValue,

    /// Chuỗi mở bằng `"` tại `offset` nhưng không có `"` đóng.
    UnterminatedString {
        /// Offset dấu `"` mở.
        offset: u64,
    },

    /// Gặp `}`/`]` khi không có container nào đang mở.
    UnexpectedClose {
        /// Offset dấu đóng.
        offset: u64,
    },

    /// Dấu đóng không khớp loại với dấu mở (`{` … `]`).
    MismatchedBracket {
        /// Offset dấu đóng sai.
        offset: u64,
    },

    /// Container mở tại `offset` không bao giờ được đóng.
    Unclosed {
        /// Offset dấu mở.
        offset: u64,
    },

    /// Có dữ liệu không phải whitespace sau giá trị gốc.
    TrailingData {
        /// Offset byte thừa đầu tiên.
        offset: u64,
    },

    /// Cú pháp sai cục bộ (phát hiện khi duyệt nút).
    Syntax {
        /// Offset byte gây lỗi.
        offset: u64,
        /// Mô tả thứ được mong đợi.
        expected: &'static str,
    },

    /// Vi phạm ngữ pháp JSON (RFC 8259) phát hiện khi kiểm tra chặt chẽ.
    Invalid {
        /// Offset byte gây lỗi.
        offset: u64,
        /// Mô tả lỗi.
        reason: &'static str,
    },

    /// Không ghi được dữ liệu đầu ra (đĩa đầy, mất quyền ghi…).
    Output {
        /// Lỗi I/O gốc.
        source: std::io::Error,
    },

    /// File đầu ra trùng file đầu vào (đang được đọc bằng mmap).
    SameFile {
        /// Đường dẫn bị trùng.
        path: PathBuf,
    },

    /// Thao tác sửa không thực hiện được (ví dụ xoá nút gốc, dữ liệu đã đổi).
    EditRefused {
        /// Lý do.
        reason: &'static str,
    },

    /// Tác vụ bị người dùng huỷ.
    Cancelled,

    /// Biểu thức đường dẫn (`$.a[0]`) sai cú pháp.
    InvalidPath {
        /// Vị trí byte trong chuỗi đường dẫn.
        position: usize,
        /// Mô tả lỗi.
        reason: &'static str,
    },

    /// Đường dẫn hợp lệ nhưng không tồn tại trong dữ liệu.
    PathNotFound {
        /// Tiền tố đường dẫn tới đoạn không tìm thấy (gồm đoạn đó).
        path: String,
    },

    /// Bảng chỉ dựng được từ mảng.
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

impl fmt::Display for JvError {
    /// Thông báo theo ngôn ngữ của luồng đang in (lý do lỗi là khoá tiếng Việt, dịch lúc này).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let msg = match self {
            Self::Io { path, source } => {
                tr!("không đọc được file {0}: {1}", path.display(), source)
            }
            Self::EmptyFile => tr!("file rỗng"),
            Self::NoRootValue => tr!("không có giá trị JSON gốc"),
            Self::UnterminatedString { offset } => {
                tr!("chuỗi không có dấu đóng, bắt đầu tại offset {0}", offset)
            }
            Self::UnexpectedClose { offset } => tr!("dấu đóng thừa tại offset {0}", offset),
            Self::MismatchedBracket { offset } => tr!("dấu đóng không khớp tại offset {0}", offset),
            Self::Unclosed { offset } => tr!("container mở tại offset {0} chưa được đóng", offset),
            Self::TrailingData { offset } => {
                tr!("dữ liệu thừa sau giá trị gốc tại offset {0}", offset)
            }
            Self::Syntax { offset, expected } => {
                tr!("lỗi cú pháp tại offset {0}: cần {1}", offset, t(expected))
            }
            Self::Invalid { offset, reason } => {
                tr!("JSON không hợp lệ tại offset {0}: {1}", offset, t(reason))
            }
            Self::Output { source } => tr!("không ghi được dữ liệu đầu ra: {0}", source),
            Self::SameFile { path } => tr!("file đầu ra trùng file đầu vào: {0}", path.display()),
            Self::EditRefused { reason } => tr!("không sửa được: {0}", t(reason)),
            Self::Cancelled => tr!("đã huỷ"),
            Self::InvalidPath { position, reason } => {
                tr!("đường dẫn sai tại ký tự thứ {0}: {1}", position, t(reason))
            }
            Self::PathNotFound { path } => tr!("không tìm thấy: {0}", path),
            Self::NotArray { kind } => {
                tr!(
                    "cần một mảng để xem dạng bảng, nhưng giá trị là {0}",
                    t(kind)
                )
            }
        };
        f.write_str(&msg)
    }
}

impl std::error::Error for JvError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } | Self::Output { source } => Some(source),
            _ => None,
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
