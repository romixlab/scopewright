//! Each item's effects as badges, with their meaning on hover, and the badge of an item that declares none.

use crate::{Bench, View};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use sw_fake_device::FakePortwright;
use ww_self::{ApiLevelLocationOwned, Effects};

/// How many controls are named `label`.
fn count(h: &Harness<'_, View>, label: &str) -> usize {
    h.query_all_by_label(label).count()
}

#[test]
fn every_effect_has_its_badge_and_its_meaning_on_hover() {
    let bench = Bench::new(true);
    let mut h = bench.view();
    for name in [
        "read",
        "edit",
        "actuate",
        "persist",
        "destructive",
        "permanent",
        "reset",
        "outbound",
        "job",
    ] {
        assert!(count(&h, name) > 0, "a badge {name}");
    }
    assert_eq!(count(&h, "undeclared"), 0, "the fake declares every item's effects");
    h.get_by_label("destructive").scroll_to_me();
    h.run_steps(60);
    h.get_by_label("destructive").hover();
    h.run_steps(60);
    h.get_by_label_contains("loses data");
}

#[test]
fn an_item_that_declares_no_effect_says_so() {
    let device = FakePortwright::with_model(|model| {
        let store = model.traits.iter_mut().find_map(|level| match level {
            ApiLevelLocationOwned::InLine { level, .. } if level.trait_name == "StoreApi" => Some(level),
            _ => None,
        });
        let store = store.expect("the fake has a store");
        let erase = store.items.iter_mut().find(|item| item.ident == "erase").expect("erase");
        erase.meta.as_mut().expect("its effects").effects = Effects::NONE;
    });
    let bench = Bench::with(true, device);
    let mut h = bench.view();
    h.get_by_label("undeclared").scroll_to_me();
    h.run_steps(60);
    h.get_by_label("undeclared").hover();
    h.run_steps(60);
    h.get_by_label_contains("declares no effect");
}
