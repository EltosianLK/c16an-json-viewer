//! `FileSource` — ánh xạ file vào bộ nhớ (mmap), bỏ BOM UTF-8.

use std::fs::File;
use std::path::{Path, PathBuf};

use memmap2::Mmap;

use crate::error::{JvError, Result};

const UTF8_BOM: &[u8] = b"\xEF\xBB\xBF";

/// Nguồn byte chỉ-đọc của một file JSON, ánh xạ bằng mmap.
///
/// Mọi offset trong hệ thống tính tương đối với [`FileSource::bytes`] (sau BOM).
#[derive(Debug)]
pub struct FileSource {
    path: PathBuf,
    mmap: Mmap,
    body_start: usize,
}

impl FileSource {
    /// Mở và ánh xạ file.
    ///
    /// Trả [`JvError::EmptyFile`] nếu file 0 byte hoặc chỉ chứa BOM.
    pub fn open(path: &Path) -> Result<Self> {
        let io_err = |source| JvError::Io {
            path: path.to_path_buf(),
            source,
        };
        let file = File::open(path).map_err(io_err)?;
        // mmap file 0 byte lỗi trên một số OS → kiểm tra trước (Fail Fast).
        if file.metadata().map_err(io_err)?.len() == 0 {
            return Err(JvError::EmptyFile);
        }
        // SAFETY: `Mmap::map` là unsafe vì nếu tiến trình khác sửa/cắt ngắn
        // file trong lúc đang ánh xạ, nội dung slice có thể thay đổi bất ngờ
        // hoặc truy cập gây SIGBUS. Ứng dụng chỉ đọc và giả định file không
        // bị sửa khi đang mở; giới hạn này được ghi trong README.
        let mmap = unsafe { Mmap::map(&file) }.map_err(io_err)?;
        let body_start = if mmap.starts_with(UTF8_BOM) {
            UTF8_BOM.len()
        } else {
            0
        };
        if mmap.len() == body_start {
            return Err(JvError::EmptyFile);
        }
        Ok(Self {
            path: path.to_path_buf(),
            mmap,
            body_start,
        })
    }

    /// Nội dung file, đã bỏ BOM UTF-8 nếu có.
    pub fn bytes(&self) -> &[u8] {
        &self.mmap[self.body_start..]
    }

    /// Toàn bộ nội dung file, kể cả BOM (dùng khi cần giữ nguyên từng byte, ví dụ nén zip).
    pub fn raw_bytes(&self) -> &[u8] {
        &self.mmap
    }

    /// Số byte của [`FileSource::bytes`].
    pub fn len(&self) -> u64 {
        self.bytes().len() as u64
    }

    /// Luôn `false` vì file rỗng bị từ chối ở [`FileSource::open`].
    pub fn is_empty(&self) -> bool {
        self.bytes().is_empty()
    }

    /// Đường dẫn file gốc.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// Nguồn byte chỉ-đọc dùng chung giữa các luồng (mmap hoặc bộ nhớ).
///
/// Cho phép `Navigator`/`TreeModel` sở hữu dữ liệu qua `Arc` và test chạy trên `Vec<u8>`.
pub trait ByteSource: Send + Sync {
    /// Toàn bộ nội dung (đã bỏ BOM nếu có).
    fn bytes(&self) -> &[u8];
}

impl ByteSource for FileSource {
    fn bytes(&self) -> &[u8] {
        FileSource::bytes(self)
    }
}

impl ByteSource for Vec<u8> {
    fn bytes(&self) -> &[u8] {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn temp_with(content: &[u8]) -> tempfile::NamedTempFile {
        let mut f = tempfile::NamedTempFile::new().unwrap();
        f.write_all(content).unwrap();
        f.flush().unwrap();
        f
    }

    #[test]
    fn empty_file_is_rejected() {
        let f = temp_with(b"");
        assert!(matches!(
            FileSource::open(f.path()),
            Err(JvError::EmptyFile)
        ));
    }

    #[test]
    fn bom_only_file_is_empty() {
        let f = temp_with(UTF8_BOM);
        assert!(matches!(
            FileSource::open(f.path()),
            Err(JvError::EmptyFile)
        ));
    }

    #[test]
    fn bom_is_stripped_and_offsets_start_after_it() {
        let f = temp_with(b"\xEF\xBB\xBF{\"a\":1}");
        let src = FileSource::open(f.path()).unwrap();
        assert_eq!(src.bytes(), b"{\"a\":1}");
        assert_eq!(src.len(), 7);
        assert_eq!(src.bytes()[0], b'{');
    }

    #[test]
    fn plain_file_is_unchanged() {
        let f = temp_with(b"  [1, 2]\n");
        let src = FileSource::open(f.path()).unwrap();
        assert_eq!(src.bytes(), b"  [1, 2]\n");
        assert!(!src.is_empty());
        assert_eq!(src.path(), f.path());
    }

    #[test]
    fn whitespace_only_file_opens() {
        // NoRootValue là trách nhiệm của index (M2), không phải FileSource.
        let f = temp_with(b" \n\t ");
        assert_eq!(FileSource::open(f.path()).unwrap().len(), 4);
    }

    #[test]
    fn missing_file_gives_io_error() {
        let err = FileSource::open(Path::new("/khong/ton/tai.json")).unwrap_err();
        assert!(matches!(err, JvError::Io { .. }));
    }
}
