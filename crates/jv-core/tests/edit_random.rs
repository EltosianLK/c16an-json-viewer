//! Chuỗi thao tác sửa ngẫu nhiên: dữ liệu luôn là JSON hợp lệ (RFC 8259) sau mỗi bước, và
//! áp các bản vá ngược theo thứ tự ngược lại trả về đúng từng byte ban đầu.

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use jv_core::edit::{self, Patch};
use jv_core::{format, ChildEntry, Navigator, StructuralIndex};

/// Sinh số giả ngẫu nhiên (xorshift) — tái lập được, không cần crate ngoài.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// Mọi nút (gốc + con cháu), duyệt lặp.
fn entries(nav: &Navigator) -> Vec<ChildEntry> {
    let mut all = Vec::new();
    let mut stack = vec![nav.root_entry()];
    while let Some(e) = stack.pop() {
        if let Some(c) = nav.container_of(&e) {
            stack.extend(nav.children(c).map(Result::unwrap));
        }
        all.push(e);
    }
    all
}

const VALUES: [&str; 8] = [
    "0",
    "-1.5e3",
    "\"chuỗi \\\" có dấu\"",
    "true",
    "null",
    "[]",
    "{}",
    "{\"k\": [1, {\"x\": \"y\"}]}",
];

fn random_patch(bytes: &[u8], rng: &mut Rng) -> Option<Patch> {
    let index = StructuralIndex::build(bytes, &|_| {}, &AtomicBool::new(false)).unwrap();
    let nav = Navigator::new(Arc::new(bytes.to_vec()), Arc::new(index), 4);
    let all = entries(&nav);
    let e = all[rng.below(all.len())];
    let v = VALUES[rng.below(VALUES.len())];
    let key = format!("k{}\n\"", rng.below(100));
    let is_root = e == nav.root_entry();
    let result = match rng.below(5) {
        0 => edit::set_value(bytes, &e, v),
        1 if e.key.is_some() => edit::rename_key(bytes, &e, &key),
        2 if !is_root => edit::delete(bytes, &e),
        3 if !is_root => edit::insert_after(bytes, &e, Some(&key), v),
        4 => match nav.container_of(&e) {
            Some(c) if c.child_count == 0 => {
                edit::insert_into_empty(bytes, c.span(), Some(&key), v)
            }
            _ => return None,
        },
        _ => return None,
    };
    Some(result.unwrap())
}

#[test]
fn random_edits_stay_valid_and_fully_undo() {
    let original = br#"{"khach_hang": [{"ma": "KH1", "du_no": 1200.5, "tags": []},
        {"ma": "KH2", "du_no": 0, "tags": ["a", "b"]}], "meta": {}, "n": null}"#
        .to_vec();
    for seed in 1..=40u64 {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let mut bytes = original.clone();
        let mut done = Vec::new();
        for _ in 0..60 {
            let Some(p) = random_patch(&bytes, &mut rng) else {
                continue;
            };
            bytes = p.apply(&bytes).unwrap();
            let ok = format::validate(&bytes, &|_| {}, &AtomicBool::new(false));
            assert!(
                ok.is_ok(),
                "seed {seed}: {}",
                String::from_utf8_lossy(&bytes)
            );
            done.push(p);
        }
        for p in done.iter().rev() {
            bytes = p.inverse().apply(&bytes).unwrap();
        }
        assert_eq!(bytes, original, "seed {seed}");
    }
}
