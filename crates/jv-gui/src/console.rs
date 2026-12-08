//! Cửa sổ console trên Windows khi chạy ở chế độ giao diện.

/// Đóng console nếu nó chỉ thuộc về tiến trình này (mở bằng nhấp đúp trong Explorer),
/// để không có cửa sổ đen nằm cạnh giao diện. Chạy từ terminal thì console dùng chung
/// với shell → giữ nguyên. Không làm gì trên hệ điều hành khác.
pub fn release_own_console() {
    #[cfg(windows)]
    windows::release_own_console();
}

#[cfg(windows)]
mod windows {
    use windows_sys::Win32::System::Console::{FreeConsole, GetConsoleProcessList};

    pub fn release_own_console() {
        let mut pids = [0u32; 2];
        // SAFETY: truyền buffer hợp lệ và đúng độ dài; hàm chỉ ghi tối đa `len` phần tử.
        let attached = unsafe { GetConsoleProcessList(pids.as_mut_ptr(), pids.len() as u32) };
        if attached == 1 {
            // SAFETY: không có tham số; tách tiến trình khỏi console của chính nó.
            unsafe { FreeConsole() };
        }
    }
}
