//! Property test: mọi nút trong cây đã bung hết → `path_of` → `parse_path` →
//! `resolve` phải ra đúng giá trị của nút (path round-trip, spec M4).

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use jv_core::path::{parse_path, resolve};
use jv_core::{NodeKind, StructuralIndex, TreeModel};
use proptest::prelude::*;

mod common;
use common::arb_json;

/// Bung mọi nút (lặp, không đệ quy).
fn expand_all(m: &mut TreeModel) {
    let mut stack = vec![TreeModel::ROOT];
    while let Some(id) = stack.pop() {
        m.expand(id).expect("bung nút");
        stack.extend(m.children(id).unwrap_or_default());
    }
}

fn check_round_trip(m: &mut TreeModel) {
    expand_all(m);
    let rows = m.visible_rows().to_vec();
    assert_eq!(
        rows.len(),
        m.node_count(),
        "bung hết → mọi nút đều hiển thị"
    );
    for id in rows {
        let path = m.path_of(id);
        let segments = parse_path(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
        assert_eq!(segments, m.segments_of(id), "{path}");
        let found = resolve(m.navigator(), &segments).unwrap_or_else(|e| panic!("{path}: {e}"));
        match m.kind(id) {
            NodeKind::Value { entry } => assert_eq!(found.value, entry.value, "{path}"),
            // Nút nhóm → đường dẫn container chứa nó.
            NodeKind::Group {
                container_start, ..
            } => assert_eq!(found.value.start, container_start),
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(500))]

    #[test]
    fn every_node_path_resolves_back_to_it(value in arb_json(), pretty in any::<bool>(), page in 2u64..5) {
        let bytes = if pretty { serde_json::to_vec_pretty(&value) } else { serde_json::to_vec(&value) }.unwrap();
        let index = StructuralIndex::build(&bytes, &|_| {}, &AtomicBool::new(false)).unwrap();
        let mut m = TreeModel::new(Arc::new(index), Arc::new(bytes), page);
        check_round_trip(&mut m);
    }
}
