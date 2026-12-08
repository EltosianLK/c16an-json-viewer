//! `c16an-json-viewer index|get|…` chạy chế độ dòng lệnh (không mở cửa sổ).

use std::io::Write;
use std::process::Command;

fn exe() -> Command {
    Command::new(env!("CARGO_BIN_EXE_c16an-json-viewer"))
}

#[test]
fn get_prints_raw_value_and_exit_code() {
    let mut f = tempfile::Builder::new().suffix(".json").tempfile().unwrap();
    f.write_all(r#"{"a":{"b c":[1,"Việt"]}}"#.as_bytes())
        .unwrap();
    let out = exe()
        .args([
            "get".as_ref(),
            f.path().as_os_str(),
            "$.a['b c'][1]".as_ref(),
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8(out.stdout).unwrap().trim_end(),
        "\"Việt\""
    );

    let missing = exe()
        .args(["get".as_ref(), f.path().as_os_str(), "$.x".as_ref()])
        .output()
        .unwrap();
    assert!(
        !missing.status.success(),
        "không tìm thấy → mã thoát khác 0"
    );
}

#[test]
fn help_uses_the_combined_program_name() {
    let out = exe().arg("--help").output().unwrap();
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("c16an-json-viewer"), "{text}");
    assert!(text.contains("index") && text.contains("get") && text.contains("gen"));
}
