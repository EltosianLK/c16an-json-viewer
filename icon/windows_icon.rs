// Dùng chung cho build.rs của jv-gui và jv-cli (nạp bằng `include!`).
// Khi build cho Windows: nhúng icon c16an + thông tin phiên bản vào file .exe.

/// Nhúng `icon/c16an.ico` vào exe. Không làm gì khi target không phải Windows.
fn embed_windows_icon(description: &str) -> std::io::Result<()> {
    let ico = concat!(env!("CARGO_MANIFEST_DIR"), "/../../icon/c16an.ico");
    println!("cargo:rerun-if-changed={ico}");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return Ok(());
    }
    winresource::WindowsResource::new()
        .set_icon(ico)
        .set("ProductName", "c16an JSON Viewer")
        .set("FileDescription", description)
        .compile()
}
