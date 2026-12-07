//! Path round-trip qua binary: với mọi nút trong cây (bung hết), chạy
//! `jv-cli get <file> <path_of(nút)>` phải in đúng giá trị raw của nút.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use jv_core::{FileSource, NodeKind, StructuralIndex, TreeModel};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures")
        .join(name)
}

fn jv_get(file: &Path, path: &str) -> Vec<u8> {
    let out = Command::new(env!("CARGO_BIN_EXE_jv-cli"))
        .arg("get")
        .arg(file)
        .arg(path)
        .output()
        .expect("chạy jv-cli");
    assert!(
        out.status.success(),
        "{path}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}

fn check_file(name: &str) {
    let file = fixture(name);
    let src = Arc::new(FileSource::open(&file).unwrap());
    let index = StructuralIndex::build(src.bytes(), &|_| {}, &AtomicBool::new(false)).unwrap();
    let mut m = TreeModel::new(Arc::new(index), src.clone(), 2);
    let mut stack = vec![TreeModel::ROOT];
    let mut checked = 0;
    while let Some(id) = stack.pop() {
        m.expand(id).unwrap();
        stack.extend(m.children(id).unwrap_or_default());
        if let NodeKind::Value { entry } = m.kind(id) {
            let path = m.path_of(id);
            let mut want =
                src.bytes()[entry.value.start as usize..entry.value.end as usize].to_vec();
            want.push(b'\n');
            assert_eq!(jv_get(&file, &path), want, "{path}");
            checked += 1;
        }
    }
    assert!(checked > 5, "{name}: chỉ kiểm {checked} nút");
}

#[test]
fn copied_paths_work_with_get() {
    check_file("tricky_strings.json");
    check_file("bom.json");
}
