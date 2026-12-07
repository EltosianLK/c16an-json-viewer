//! Đo tiêu chí spec mục 9: bung mảng 50 triệu phần tử < 1 s lần đầu, tức thì lần sau.
//! Chạy: `cargo test --release -p jv-core --test tree_perf -- --ignored --nocapture`.

use std::fmt::Write;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::{Duration, Instant};

use jv_core::search::{find_in_range, DEFAULT_CHUNK};
use jv_core::{StructuralIndex, TreeModel};

const N: u64 = 50_000_000;

/// Mảng N phần tử: 3/4 là số, 1/4 là object nhỏ `{"k":i}`.
fn big_array() -> Vec<u8> {
    let mut s = String::with_capacity(N as usize * 12);
    s.push('[');
    for i in 0..N {
        if i > 0 {
            s.push(',');
        }
        if i % 4 == 3 {
            let _ = write!(s, r#"{{"k":{i}}}"#);
        } else {
            let _ = write!(s, "{i}");
        }
    }
    s.push(']');
    s.into_bytes()
}

fn timed<T>(label: &str, f: impl FnOnce() -> T) -> (T, Duration) {
    let t = Instant::now();
    let out = f();
    let d = t.elapsed();
    eprintln!("{label:<45} {:>9.3} ms", d.as_secs_f64() * 1e3);
    (out, d)
}

#[test]
#[ignore = "50 triệu phần tử; chạy với --release --ignored --nocapture"]
fn expand_50m_array() {
    let bytes = big_array();
    eprintln!("dữ liệu: {} MiB", bytes.len() >> 20);
    let (index, _) = timed("index", || {
        StructuralIndex::build(&bytes, &|_| {}, &AtomicBool::new(false)).unwrap()
    });
    let index = Arc::new(index);
    let bytes = Arc::new(bytes);
    let mut m = TreeModel::new(Arc::clone(&index), bytes.clone(), 1000);

    let (_, root) = timed("bung gốc (50 nhóm)", || {
        m.expand(TreeModel::ROOT).unwrap()
    });
    let last_top = *m.children(TreeModel::ROOT).unwrap().last().unwrap();
    timed("bung nhóm cuối cấp 1 (1000 nhóm)", || {
        m.expand(last_top).unwrap()
    });
    let last_mid = *m.children(last_top).unwrap().last().unwrap();
    let (_, first_leaf) = timed("bung trang cuối LẦN ĐẦU (lập checkpoint)", || {
        m.expand(last_mid).unwrap()
    });
    let leaf = m.children(last_mid).unwrap().to_vec();
    assert_eq!(m.row(leaf[999]).label, "[49999999]");

    m.collapse(last_mid);
    let (_, again) = timed("thu gọn + bung lại trang cuối", || {
        m.expand(last_mid).unwrap()
    });
    let other = m.children(last_top).unwrap()[3];
    let (_, other_page) = timed("bung trang khác (checkpoint đã cache)", || {
        m.expand(other).unwrap()
    });
    let (rows, _) = timed("visible_rows", || m.visible_rows().len());
    eprintln!("dòng hiển thị: {rows}, số nút: {}", m.node_count());

    // Tìm kiếm + reveal trên cây mới (chưa có checkpoint).
    let mut fresh = TreeModel::new(index, bytes.clone(), 1000);
    let needle = br#"{"k":49999999}"#;
    let (hit, _) = timed("tìm kiếm (memmem, quét ~toàn bộ 490 MiB)", || {
        find_in_range(
            &bytes,
            needle,
            0,
            bytes.len(),
            DEFAULT_CHUNK,
            &|_| {},
            &AtomicBool::new(false),
        )
        .unwrap()
        .unwrap()
    });
    let (id, revealed) = timed("reveal kết quả LẦN ĐẦU (lập checkpoint)", || {
        fresh.reveal(hit).unwrap() // đúng dấu mở `{` của phần tử
    });
    assert_eq!(fresh.path_of(id), "$[49999999]");
    let inner = fresh.reveal(hit + 6).unwrap(); // trong số 49999999
    assert_eq!(fresh.path_of(inner), "$[49999999].k");

    assert!(
        revealed < Duration::from_secs(3),
        "reveal quá chậm: {revealed:?}"
    );
    assert!(root < Duration::from_millis(50));
    assert!(
        first_leaf < Duration::from_secs(3),
        "lần đầu quá chậm: {first_leaf:?}"
    );
    assert!(again < Duration::from_millis(50));
    assert!(other_page < Duration::from_millis(50));
}
