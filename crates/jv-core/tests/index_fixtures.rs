//! Test tích hợp: FileSource (mmap) + StructuralIndex trên file mẫu trong `tests/fixtures`.

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use jv_core::{FileSource, JvError, StructuralIndex, ValueKind};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures")
        .join(name)
}

fn index_file(name: &str) -> Result<(FileSource, StructuralIndex), JvError> {
    let src = FileSource::open(&fixture(name))?;
    let idx = StructuralIndex::build(src.bytes(), &|_| {}, &AtomicBool::new(false))?;
    Ok((src, idx))
}

#[test]
fn bom_file_offsets_start_after_bom() {
    let (src, idx) = index_file("bom.json").unwrap();
    assert_eq!(src.bytes()[0], b'{');
    assert_eq!(idx.root().span.start, 0);
    assert_eq!(idx.container_count(), 3);
    let arr = idx.container_at(5).expect("mảng tại offset 5");
    assert_eq!(arr.child_count, 3);
}

#[test]
fn tricky_strings_keep_structure() {
    let (_, idx) = index_file("tricky_strings.json").unwrap();
    let c: Vec<_> = idx.containers().iter().map(|c| c.child_count).collect();
    // gốc{3}, mảng[3], [], {}, [1,[2,[3]]], [2,[3]], [3]
    assert_eq!(c, vec![3, 3, 0, 0, 2, 2, 1]);
}

#[test]
fn scalar_root_is_single_value() {
    let (_, idx) = index_file("scalar_root.json").unwrap();
    assert_eq!(idx.root().kind, ValueKind::String);
    assert_eq!(idx.container_count(), 0);
}

#[test]
fn error_fixtures_report_offsets() {
    let cases = [
        ("mismatched.json", Some(11)),
        ("truncated_string.json", Some(5)),
        ("trailing.json", Some(8)),
        ("whitespace_only.json", None),
    ];
    for (name, off) in cases {
        let err = index_file(name).expect_err(name);
        assert_eq!(err.offset(), off, "{name}: {err}");
    }
    assert!(matches!(
        index_file("mismatched.json"),
        Err(JvError::MismatchedBracket { .. })
    ));
    assert!(matches!(
        index_file("truncated_string.json"),
        Err(JvError::UnterminatedString { .. })
    ));
    assert!(matches!(
        index_file("trailing.json"),
        Err(JvError::TrailingData { .. })
    ));
    assert!(matches!(
        index_file("whitespace_only.json"),
        Err(JvError::NoRootValue)
    ));
}

/// File sparse > 4 GB: `[` + lỗ 4,5 GB (byte 0) + `]`. Builder không validate
/// byte vô hướng nên đây là cách rẻ để kiểm tra offset `u64` thật.
/// Chậm ở bản debug → `cargo test --release -- --ignored`.
#[test]
#[ignore = "quét 4,5 GB; chạy với --release --ignored"]
fn offsets_beyond_4gb_on_sparse_file() {
    use std::io::{Seek, SeekFrom, Write};
    const HOLE: u64 = 4_500_000_000;
    let mut f = tempfile::NamedTempFile::new().unwrap();
    f.write_all(b"[").unwrap();
    f.seek(SeekFrom::Start(HOLE + 1)).unwrap();
    f.write_all(b",1]").unwrap();
    f.flush().unwrap();

    let src = FileSource::open(f.path()).unwrap();
    let idx = StructuralIndex::build(src.bytes(), &|_| {}, &AtomicBool::new(false)).unwrap();
    let root = idx.containers()[0];
    assert_eq!(root.end, HOLE + 4);
    assert!(root.end > u64::from(u32::MAX));
    assert_eq!(root.child_count, 2);
}
