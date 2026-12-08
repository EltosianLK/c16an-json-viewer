//! Báo tiến độ và kiểm tra huỷ theo chu kỳ byte — dùng chung cho lập chỉ mục và định dạng.

use std::sync::atomic::{AtomicBool, Ordering};

use crate::error::{JvError, Result};

/// Gọi `progress(pos)` và kiểm tra `cancel` mỗi khi vượt mốc `next`.
pub(crate) struct Ticker<'a> {
    /// Mốc byte kế tiếp sẽ báo tiến độ.
    pub(crate) next: usize,
    interval: usize,
    progress: &'a dyn Fn(u64),
    cancel: &'a AtomicBool,
}

impl<'a> Ticker<'a> {
    pub(crate) fn new(
        start: usize,
        interval: u64,
        progress: &'a dyn Fn(u64),
        cancel: &'a AtomicBool,
    ) -> Self {
        let interval = usize::try_from(interval.max(1)).unwrap_or(usize::MAX);
        Self {
            next: start.saturating_add(interval),
            interval,
            progress,
            cancel,
        }
    }

    /// Báo tiến độ nếu đã vượt mốc; huỷ → [`JvError::Cancelled`].
    #[inline]
    pub(crate) fn tick(&mut self, pos: usize) -> Result<()> {
        if pos < self.next {
            return Ok(());
        }
        self.next = pos.saturating_add(self.interval);
        (self.progress)(pos as u64);
        if self.cancel.load(Ordering::Relaxed) {
            return Err(JvError::Cancelled);
        }
        Ok(())
    }

    /// Báo tiến độ cuối cùng (thường là tổng số byte).
    pub(crate) fn finish(&self, pos: usize) {
        (self.progress)(pos as u64);
    }
}
