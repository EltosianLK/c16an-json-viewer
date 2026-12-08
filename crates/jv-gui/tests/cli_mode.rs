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

fn json_file(content: &str) -> tempfile::NamedTempFile {
    let mut f = tempfile::Builder::new().suffix(".json").tempfile().unwrap();
    f.write_all(content.as_bytes()).unwrap();
    f
}

fn run(args: &[&std::ffi::OsStr]) -> std::process::Output {
    exe().args(args).output().unwrap()
}

#[test]
fn check_reports_line_column_and_exit_code() {
    let good = json_file(r#"{"a":[1,2]}"#);
    let out = run(&["check".as_ref(), good.path().as_os_str()]);
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("JSON hợp lệ"));

    let bad = json_file("{\n  \"a\": [1,\n    2,]\n}");
    let out = run(&["check".as_ref(), bad.path().as_os_str()]);
    assert!(!out.status.success(), "JSON sai → mã thoát khác 0");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("dấu phẩy thừa"), "{err}");
    assert!(err.contains("dòng 3, cột 7"), "{err}");
    assert!(err.contains("│       ^"), "{err}");
}

#[test]
fn pretty_to_file_then_compact_to_stdout_round_trips() {
    let src = r#"{"x":[true,null,{"y":"Việt"}],"z":{}}"#;
    let input = json_file(src);
    let dir = tempfile::tempdir().unwrap();
    let pretty = dir.path().join("dep.json");
    let out = run(&[
        "pretty".as_ref(),
        input.path().as_os_str(),
        "--indent".as_ref(),
        "4".as_ref(),
        "-o".as_ref(),
        pretty.as_os_str(),
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = std::fs::read_to_string(&pretty).unwrap();
    assert!(text.starts_with("{\n    \"x\": [\n        true,"), "{text}");

    let out = run(&["compact".as_ref(), pretty.as_os_str()]);
    assert!(out.status.success());
    assert_eq!(String::from_utf8(out.stdout).unwrap(), src);
}

#[test]
fn formatting_refuses_to_overwrite_its_input() {
    let f = json_file("[1, 2]");
    let out = run(&[
        "compact".as_ref(),
        f.path().as_os_str(),
        "-o".as_ref(),
        f.path().as_os_str(),
    ]);
    assert!(!out.status.success());
    assert_eq!(std::fs::read_to_string(f.path()).unwrap(), "[1, 2]");
}

#[test]
fn zip_replaces_json_extension_and_keeps_file_name() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("Báo cáo.json");
    std::fs::write(&input, "[1, 2, 3]").unwrap();
    let out = run(&["zip".as_ref(), input.as_os_str()]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("Báo cáo.zip"), "{stdout}");
    let zip = std::fs::read(dir.path().join("Báo cáo.zip")).unwrap();
    let name = "Báo cáo.json".as_bytes();
    assert_eq!(&zip[30..30 + name.len()], name);
}
