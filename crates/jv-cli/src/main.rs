//! `jv-cli` — lập chỉ mục, lấy giá trị theo đường dẫn, sinh dữ liệu test.

fn main() -> std::process::ExitCode {
    jv_cli::run(std::env::args_os())
}
