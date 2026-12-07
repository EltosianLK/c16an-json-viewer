//! Bộ sinh JSON ngẫu nhiên dùng chung cho các property test.
// Mỗi file test chỉ dùng một phần các hàm ở đây.
#![allow(dead_code)]

use jv_core::ValueKind;
use proptest::prelude::*;
use serde_json::Value;

pub fn tricky_string() -> impl Strategy<Value = String> {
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

pub fn arb_json() -> impl Strategy<Value = Value> {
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

pub fn kind_of(v: &Value) -> ValueKind {
    match v {
        Value::Null => ValueKind::Null,
        Value::Bool(_) => ValueKind::Bool,
        Value::Number(_) => ValueKind::Number,
        Value::String(_) => ValueKind::String,
        Value::Array(_) => ValueKind::Array,
        Value::Object(_) => ValueKind::Object,
    }
}
