//! Ghi file đầu ra an toàn — dùng chung cho định dạng (compact/pretty) và nén zip.
//!
//! Ghi vào `<out>.part`, đổi tên thành `out` khi thành công; lỗi hoặc huỷ thì xoá file
//! tạm, file `out` cũ (nếu có) giữ nguyên.

use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};

use crate::error::{JvError, Result};

/// Bộ đệm ghi file đầu ra.
const OUT_BUFFER: usize = 4 << 20;

/// Chạy `write` trên bộ ghi của `<out>.part`, rồi flush và đổi tên thành `out`.
pub fn write_atomically<T>(
    out: &Path,
    write: impl FnOnce(&mut BufWriter<File>) -> Result<T>,
) -> Result<T> {
    let part = part_path(out);
    let result = write_part(&part, write).and_then(|value| {
        fs::rename(&part, out).map_err(|e| io_error(out, e))?;
        Ok(value)
    });
    if result.is_err() {
        // Dọn file tạm; nếu không xoá được thì lỗi gốc vẫn quan trọng hơn.
        let _ = fs::remove_file(&part);
    }
    result
}

fn write_part<T>(part: &Path, write: impl FnOnce(&mut BufWriter<File>) -> Result<T>) -> Result<T> {
    let file = File::create(part).map_err(|e| io_error(part, e))?;
    let mut w = BufWriter::with_capacity(OUT_BUFFER, file);
    let value = write(&mut w)?;
    w.flush().map_err(|e| io_error(part, e))?;
    Ok(value)
}

/// Từ chối ghi đè lên chính file đang đọc (file đầu vào được ánh xạ bằng mmap).
pub fn ensure_distinct(input: &Path, output: &Path) -> Result<()> {
    match (fs::canonicalize(input), fs::canonicalize(output)) {
        (Ok(a), Ok(b)) if a == b => Err(JvError::SameFile { path: b }),
        _ => Ok(()),
    }
}

/// `<out>.part`.
fn part_path(out: &Path) -> PathBuf {
    let mut name = out.as_os_str().to_owned();
    name.push(".part");
    PathBuf::from(name)
}

fn io_error(path: &Path, source: io::Error) -> JvError {
    JvError::Io {
        path: path.to_path_buf(),
        source,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::{format_to_file, Style};
    use std::sync::atomic::AtomicBool;

    #[test]
    fn format_to_file_is_atomic() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out.json");
        let cancel = AtomicBool::new(false);
        format_to_file(b"[ 1 , 2 ]", Style::Compact, &out, &|_| {}, &cancel).unwrap();
        assert_eq!(fs::read_to_string(&out).unwrap(), "[1,2]");
        // Lỗi giữa chừng: file cũ giữ nguyên, không để lại file tạm.
        let err = format_to_file(b"[1,,2]", Style::Compact, &out, &|_| {}, &cancel);
        assert!(err.is_err());
        assert_eq!(fs::read_to_string(&out).unwrap(), "[1,2]");
        assert!(!part_path(&out).exists());
    }

    #[test]
    fn same_input_and_output_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("a.json");
        fs::write(&f, "[]").unwrap();
        let alias = dir.path().join(".").join("a.json");
        assert!(matches!(
            ensure_distinct(&f, &alias),
            Err(JvError::SameFile { .. })
        ));
        assert!(ensure_distinct(&f, &dir.path().join("b.json")).is_ok());
    }
}
