//! The approval strip above the terminal (AI-29).

use crate::Bench;
use egui_kittest::kittest::Queryable as _;

#[test]
fn no_strip_while_no_call_waits() {
    let bench = Bench::new();
    let h = bench.tile();
    assert!(h.query_by_label("waiting for you").is_none());
}
