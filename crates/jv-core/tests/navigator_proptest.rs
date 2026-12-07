//! Property test (spec mục 8.2): JSON ngẫu nhiên → index → duyệt toàn cây bằng
//! Navigator; mỗi `ChildEntry` phải decode ra đúng giá trị serde_json tương ứng.

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use jv_core::path::decode_string;
use jv_core::{ChildEntry, Navigator, StructuralIndex};
use proptest::prelude::*;

mod common;
use common::{arb_json, kind_of};
use serde_json::Value;

fn slice(bytes: &[u8], e: &ChildEntry) -> Value {
    serde_json::from_slice(&bytes[e.value.start as usize..e.value.end as usize])
        .unwrap_or_else(|err| panic!("span {:?} không parse được: {err}", e.value))
}

/// Kiểm tra các con của `entry` khớp `expected` (danh sách (key, value)),
/// kể cả truy cập ngẫu nhiên qua checkpoint; trả về các cặp con để duyệt tiếp.
fn check_children<'v>(
    nav: &Navigator,
    entry: &ChildEntry,
    expected: Vec<(Option<&'v String>, &'v Value)>,
) -> Vec<(ChildEntry, &'v Value)> {
    let c = *nav
        .container_of(entry)
        .expect("container phải có trong index");
    assert_eq!(c.child_count, expected.len() as u64, "child_count");
    let kids: Vec<ChildEntry> = nav
        .children(&c)
        .collect::<Result<_, _>>()
        .expect("duyệt con");
    assert_eq!(kids.len(), expected.len());
    for (i, (kid, (key, value))) in kids.iter().zip(&expected).enumerate() {
        assert_eq!(kid.index, i as u64);
        assert_eq!(kid.kind, kind_of(value));
        assert_eq!(&slice(nav.bytes(), kid), *value);
        match (key, kid.key) {
            (Some(k), Some(span)) => assert_eq!(&decode_string(nav.bytes(), span), *k),
            (None, None) => {}
            other => panic!("key không khớp: {other:?}"),
        }
        assert_eq!(
            nav.nth_child(&c, i as u64).expect("nth_child").as_ref(),
            Some(kid)
        );
    }
    kids.into_iter()
        .zip(expected.into_iter().map(|(_, v)| v))
        .collect()
}

fn check_document(value: &Value, pretty: bool, page: u64) {
    let bytes = if pretty {
        serde_json::to_vec_pretty(value)
    } else {
        serde_json::to_vec(value)
    }
    .expect("serialize");
    // Kỳ vọng lấy từ chính văn bản (tránh sai lệch làm tròn số thực của parser).
    let expected: Value = serde_json::from_slice(&bytes).expect("parse lại");
    let index = StructuralIndex::build(&bytes, &|_| {}, &AtomicBool::new(false)).expect("index");
    let nav = Navigator::new(Arc::new(bytes.clone()), Arc::new(index), page);

    let root = nav.root_entry();
    assert_eq!(slice(&bytes, &root), expected);
    let mut stack = vec![(root, &expected)];
    while let Some((entry, value)) = stack.pop() {
        let children = match value {
            Value::Array(a) => a.iter().map(|v| (None, v)).collect(),
            Value::Object(o) => o.iter().map(|(k, v)| (Some(k), v)).collect(),
            _ => {
                assert!(nav.container_of(&entry).is_none());
                continue;
            }
        };
        stack.extend(check_children(&nav, &entry, children));
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    #[test]
    fn navigator_matches_serde_json(value in arb_json(), pretty in any::<bool>(), page in 1u64..5) {
        check_document(&value, pretty, page);
    }
}
