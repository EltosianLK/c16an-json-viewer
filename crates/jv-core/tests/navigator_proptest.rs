//! Property test (spec mục 8.2): JSON ngẫu nhiên → index → duyệt toàn cây bằng
//! Navigator; mỗi `ChildEntry` phải decode ra đúng giá trị serde_json tương ứng.

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use jv_core::path::decode_string;
use jv_core::{ChildEntry, Navigator, StructuralIndex, ValueKind};
use proptest::prelude::*;
use serde_json::Value;

fn tricky_string() -> impl Strategy<Value = String> {
    prop_oneof![
        any::<String>(),
        prop::sample::select(vec![
            String::new(),
            "\"".into(),
            "\\".into(),
            "\\\"".into(),
            "{]},[:".into(),
            "Tiếng Việt có dấu".into(),
            "\u{0}\u{1f}\n\t".into(),
            "😀 \u{2028}".into(),
        ]),
    ]
}

fn arb_json() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::Bool),
        any::<i64>().prop_map(Value::from),
        any::<u64>().prop_map(Value::from),
        any::<f64>()
            .prop_filter("hữu hạn", |f| f.is_finite())
            .prop_map(Value::from),
        tricky_string().prop_map(Value::String),
    ];
    leaf.prop_recursive(6, 96, 12, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..12).prop_map(Value::Array),
            prop::collection::vec((tricky_string(), inner), 0..12)
                .prop_map(|kv| Value::Object(kv.into_iter().collect())),
        ]
    })
}

fn kind_of(v: &Value) -> ValueKind {
    match v {
        Value::Null => ValueKind::Null,
        Value::Bool(_) => ValueKind::Bool,
        Value::Number(_) => ValueKind::Number,
        Value::String(_) => ValueKind::String,
        Value::Array(_) => ValueKind::Array,
        Value::Object(_) => ValueKind::Object,
    }
}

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
