//! Lệnh `check` (kiểm tra cấu trúc), `compact` (thu gọn) và `pretty` (định dạng đẹp).

use std::io::{BufWriter, Write};
use std::path::Path;
use std::sync::atomic::AtomicBool;

use anyhow::anyhow;
use jv_core::format::{self, Indent, Style, Summary};
use jv_core::location::Diagnostic;
use jv_core::preview::{group_digits as group, human_size as human};
use jv_core::{FileSource, JvError};

use crate::{with_progress, MIB};

/// Lỗi dữ liệu → thông báo nhiều dòng có dòng/cột và đoạn trích chỉ đúng chỗ sai.
pub(crate) fn explain(err: JvError, bytes: &[u8]) -> anyhow::Error {
    match Diagnostic::new(&err, bytes) {
        Some(d) => anyhow!(
            "{}\n  tại {}\n  │ {}\n  │ {}",
            d.message,
            d.position(),
            d.excerpt,
            d.caret_line()
        ),
        None => err.into(),
    }
}

/// Một dòng thống kê: kích thước, số giá trị, độ sâu, thời gian, tốc độ.
/// Tốc độ chỉ in với file từ 1 MiB (file nhỏ đo không có nghĩa).
fn describe(len: u64, s: &Summary, secs: f64) -> String {
    let speed = if len >= MIB {
        format!(" ({:.0} MiB/s)", len as f64 / MIB as f64 / secs.max(1e-9))
    } else {
        String::new()
    };
    format!(
        "{} · {} giá trị · sâu tối đa {} · {secs:.2} s{speed}",
        human(len),
        group(s.values),
        s.max_depth
    )
}

pub(crate) fn cmd_check(file: &Path) -> anyhow::Result<()> {
    let src = FileSource::open(file)?;
    let cancel = AtomicBool::new(false);
    let (result, secs) = with_progress("Đang kiểm tra", src.len(), |p| {
        format::validate(src.bytes(), p, &cancel)
    });
    let summary = result.map_err(|e| explain(e, src.bytes()))?;
    println!(
        "JSON hợp lệ: {} · {}",
        file.display(),
        describe(src.len(), &summary, secs)
    );
    Ok(())
}

/// `compact` / `pretty`: ghi ra `out` (an toàn qua file tạm) hoặc stdout.
pub(crate) fn cmd_format(file: &Path, out: Option<&Path>, style: Style) -> anyhow::Result<()> {
    let src = FileSource::open(file)?;
    let cancel = AtomicBool::new(false);
    let Some(out) = out else {
        let mut w = BufWriter::with_capacity(4 * MIB as usize, std::io::stdout().lock());
        format::write_formatted(src.bytes(), style, &mut w, &|_| {}, &cancel)
            .map_err(|e| explain(e, src.bytes()))?;
        w.flush()?;
        return Ok(());
    };
    format::ensure_distinct(file, out)?;
    let (result, secs) = with_progress("Đang ghi", src.len(), |p| {
        format::format_to_file(src.bytes(), style, out, p, &cancel)
    });
    let summary = result.map_err(|e| explain(e, src.bytes()))?;
    let written = std::fs::metadata(out).map_or(0, |m| m.len());
    println!(
        "Đã ghi {} ({}) · đầu vào {}",
        out.display(),
        human(written),
        describe(src.len(), &summary, secs)
    );
    Ok(())
}

/// Kiểu thụt lề từ tham số dòng lệnh.
pub(crate) fn indent(spaces: u8, tab: bool) -> Indent {
    if tab {
        Indent::Tab
    } else {
        Indent::Spaces(spaces)
    }
}
