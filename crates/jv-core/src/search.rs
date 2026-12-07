//! Tìm chuỗi byte thô trong toàn file (phân biệt hoa thường, cả key lẫn value).
//!
//! Tìm theo khối để báo tiến độ và huỷ được; các khối gối nhau `needle.len() - 1`
//! byte nên không bỏ sót kết quả nằm vắt qua ranh giới khối.

use std::sync::atomic::{AtomicBool, Ordering};

use memchr::memmem::Finder;

use crate::error::{JvError, Result};

/// Kích thước khối mặc định khi tìm có tiến độ.
pub const DEFAULT_CHUNK: usize = 64 << 20;

/// Vị trí đầu tiên của `needle` tại hoặc sau `from` (không tiến độ, không huỷ).
pub fn find_next(bytes: &[u8], needle: &[u8], from: u64) -> Option<u64> {
    let from = usize::try_from(from).ok().filter(|&f| f <= bytes.len())?;
    Finder::new(needle)
        .find(&bytes[from..])
        .map(|i| (from + i) as u64)
}

/// Tìm `needle` bắt đầu trong `[start, end)`; gọi `progress(số byte đã quét)` sau
/// mỗi khối `chunk` byte, kiểm tra `cancel` trước mỗi khối.
pub fn find_in_range(
    bytes: &[u8],
    needle: &[u8],
    start: usize,
    end: usize,
    chunk: usize,
    progress: &dyn Fn(u64),
    cancel: &AtomicBool,
) -> Result<Option<u64>> {
    if needle.is_empty() {
        return Ok(None);
    }
    let finder = Finder::new(needle);
    let end = end.min(bytes.len());
    let chunk = chunk.max(needle.len());
    let mut pos = start;
    while pos < end {
        if cancel.load(Ordering::Relaxed) {
            return Err(JvError::Cancelled);
        }
        let chunk_end = (pos + chunk).min(end);
        // Cho phép kết quả bắt đầu trước `chunk_end` nhưng kết thúc sau nó.
        let window_end = (chunk_end + needle.len() - 1).min(bytes.len());
        if let Some(i) = finder.find(&bytes[pos..window_end]) {
            return Ok(Some((pos + i) as u64));
        }
        progress((chunk_end - start) as u64);
        pos = chunk_end;
    }
    Ok(None)
}

/// Tìm từ `from` tới cuối file; không thấy thì quay vòng tìm từ đầu tới `from`.
/// Tiến độ tính trên toàn bộ số byte đã quét (tối đa `bytes.len()`).
pub fn find_wrapping(
    bytes: &[u8],
    needle: &[u8],
    from: u64,
    chunk: usize,
    progress: &dyn Fn(u64),
    cancel: &AtomicBool,
) -> Result<Option<u64>> {
    let from = usize::try_from(from).unwrap_or(usize::MAX).min(bytes.len());
    let first = find_in_range(bytes, needle, from, bytes.len(), chunk, progress, cancel)?;
    if first.is_some() {
        return Ok(first);
    }
    let done = (bytes.len() - from) as u64;
    let shifted = |p: u64| progress(done + p);
    find_in_range(bytes, needle, 0, from, chunk, &shifted, cancel)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn no_cancel() -> AtomicBool {
        AtomicBool::new(false)
    }

    #[test]
    fn find_next_basic() {
        let b = br#"{"ab":"xab"}"#;
        assert_eq!(find_next(b, b"ab", 0), Some(2));
        assert_eq!(find_next(b, b"ab", 3), Some(8));
        assert_eq!(find_next(b, b"ab", 9), None);
        assert_eq!(find_next(b, b"ab", 999), None);
        assert_eq!(find_next(b, b"AB", 0), None, "phân biệt hoa thường");
    }

    #[test]
    fn match_across_chunk_boundary_is_found() {
        let needle = "Việ".as_bytes(); // 5 byte, có ký tự nhiều byte
        let mut b = vec![b'.'; 100];
        b[48..53].copy_from_slice(needle);
        for chunk in [1, 7, 10, 50, 51, 1000] {
            let got = find_in_range(&b, needle, 0, b.len(), chunk, &|_| {}, &no_cancel());
            assert_eq!(got.unwrap(), Some(48), "chunk {chunk}");
        }
    }

    #[test]
    fn range_end_limits_match_start_only() {
        let b = b"....needle..";
        // Bắt đầu tại 4 < end=5 → tìm thấy dù kết thúc sau end.
        assert_eq!(
            find_in_range(b, b"needle", 0, 5, 2, &|_| {}, &no_cancel()).unwrap(),
            Some(4)
        );
        assert_eq!(
            find_in_range(b, b"needle", 0, 4, 2, &|_| {}, &no_cancel()).unwrap(),
            None
        );
    }

    #[test]
    fn wrapping_search_and_progress() {
        let b = b"abc....abc....";
        let calls = RefCell::new(Vec::new());
        let progress = |p: u64| calls.borrow_mut().push(p);
        assert_eq!(
            find_wrapping(b, b"abc", 1, 4, &progress, &no_cancel()).unwrap(),
            Some(7)
        );
        assert_eq!(
            find_wrapping(b, b"abc", 8, 4, &progress, &no_cancel()).unwrap(),
            Some(0)
        );
        assert_eq!(
            find_wrapping(b, b"zzz", 5, 4, &progress, &no_cancel()).unwrap(),
            None
        );
        let last = *calls.borrow().last().unwrap();
        assert_eq!(last, b.len() as u64, "quét hết file khi không thấy");
    }

    #[test]
    fn cancel_and_empty_needle() {
        let b = vec![b'x'; 1000];
        let cancelled = find_in_range(&b, b"y", 0, b.len(), 10, &|_| {}, &AtomicBool::new(true));
        assert!(matches!(cancelled, Err(JvError::Cancelled)));
        assert_eq!(
            find_in_range(&b, b"", 0, b.len(), 10, &|_| {}, &no_cancel()).unwrap(),
            None
        );
    }
}
