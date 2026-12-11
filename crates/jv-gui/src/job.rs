//! Tác vụ nền (lập chỉ mục, tìm kiếm) chạy trong `std::thread`, giao tiếp qua `mpsc`.
//!
//! Drop một `Job` sẽ bật cờ huỷ → mở file mới khi đang index file cũ tự huỷ job cũ.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::Instant;

use jv_core::{JvError, Result};

/// Tin nhắn từ luồng nền.
enum Msg<T> {
    Progress(u64),
    Done(Result<T>),
}

/// Một tác vụ nền đang chạy, trả về `T`.
pub struct Job<T> {
    label: String,
    rx: Receiver<Msg<T>>,
    cancel: Arc<AtomicBool>,
    started: Instant,
    total: u64,
    done: u64,
}

impl<T: Send + 'static> Job<T> {
    /// Chạy `work(progress, cancel)` ở luồng mới. `notify` được gọi mỗi khi có tin
    /// (GUI truyền `ctx.request_repaint`). `total` = tổng byte để tính phần trăm.
    pub fn spawn<W, N>(label: impl Into<String>, total: u64, notify: N, work: W) -> Self
    where
        W: FnOnce(&dyn Fn(u64), &AtomicBool) -> Result<T> + Send + 'static,
        N: Fn() + Send + 'static,
    {
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&cancel);
        // Thông báo / lỗi tạo ở luồng nền theo ngôn ngữ của giao diện.
        let lang = jv_core::i18n::lang();
        std::thread::spawn(move || {
            jv_core::i18n::set_lang(lang);
            let progress = |p: u64| {
                // Bên nhận đã bị drop (job bị huỷ) → bỏ qua lỗi gửi.
                let _ = tx.send(Msg::Progress(p));
                notify();
            };
            let result = work(&progress, &flag);
            let _ = tx.send(Msg::Done(result));
            notify();
        });
        Self {
            label: label.into(),
            rx,
            cancel,
            started: Instant::now(),
            total,
            done: 0,
        }
    }

    /// Nhận các tin đang chờ; trả kết quả khi job xong (một lần).
    pub fn poll(&mut self) -> Option<Result<T>> {
        loop {
            match self.rx.try_recv() {
                Ok(Msg::Progress(p)) => self.done = p,
                Ok(Msg::Done(result)) => return Some(result),
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => return Some(Err(JvError::Cancelled)),
            }
        }
    }
}

impl<T> Job<T> {
    /// Yêu cầu huỷ (luồng nền dừng ở lần kiểm tra kế tiếp).
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    /// Nhãn hiển thị, ví dụ "Đang lập chỉ mục".
    pub fn label(&self) -> &str {
        &self.label
    }

    /// Tỉ lệ hoàn thành 0..=1.
    pub fn fraction(&self) -> f32 {
        if self.total == 0 {
            return 0.0;
        }
        (self.done as f64 / self.total as f64).clamp(0.0, 1.0) as f32
    }

    /// Thời gian đã chạy.
    pub fn elapsed(&self) -> std::time::Duration {
        self.started.elapsed()
    }

    /// Tốc độ xử lý (byte/giây) từ lúc bắt đầu.
    pub fn bytes_per_sec(&self) -> f64 {
        self.done as f64 / self.started.elapsed().as_secs_f64().max(1e-3)
    }
}

impl<T> Drop for Job<T> {
    fn drop(&mut self) {
        self.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn wait<T: Send + 'static>(job: &mut Job<T>) -> Result<T> {
        for _ in 0..500 {
            if let Some(r) = job.poll() {
                return r;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        panic!("job không xong");
    }

    #[test]
    fn reports_progress_and_result() {
        let mut job = Job::spawn(
            "thử",
            100,
            || {},
            |progress, _| {
                progress(50);
                Ok(42)
            },
        );
        assert_eq!(wait(&mut job).unwrap(), 42);
        assert_eq!(job.fraction(), 0.5);
        assert_eq!(job.label(), "thử");
    }

    #[test]
    fn drop_cancels_running_work() {
        let observed = Arc::new(AtomicBool::new(false));
        let seen = Arc::clone(&observed);
        let job = Job::spawn(
            "chạy lâu",
            0,
            || {},
            move |_, cancel| {
                while !cancel.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(1));
                }
                seen.store(true, Ordering::Relaxed);
                Err::<(), _>(JvError::Cancelled)
            },
        );
        drop(job);
        for _ in 0..500 {
            if observed.load(Ordering::Relaxed) {
                return;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        panic!("luồng nền không nhận được lệnh huỷ");
    }

    #[test]
    fn errors_are_forwarded() {
        let mut job = Job::spawn(
            "lỗi",
            0,
            || {},
            |_, _| Err::<(), _>(JvError::TrailingData { offset: 7 }),
        );
        assert_eq!(wait(&mut job).unwrap_err().offset(), Some(7));
    }
}
