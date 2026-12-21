//! Expand all and collapse all: the whole tree from the header, one trait with everything below it from its own
//! header.

use crate::{Bench, View, click};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use sw_fake_device::FakePortwright;
use ww_self::{ApiItemOwned, ApiLevelLocationOwned};

/// Scrolls to the control `label`, then clicks it.
fn click_there(h: &mut Harness<'_, View>, label: &str) {
    h.get_by_label(label).scroll_to_me();
    h.run_steps(6);
    click(h, label);
    h.run_steps(20);
}

fn shows(h: &Harness<'_, View>, label: &str) -> bool {
    h.query_by_label(label).is_some()
}

#[test]
fn the_header_folds_and_unfolds_the_whole_tree() {
    let bench = Bench::new(true);
    let mut h = bench.view();
    assert!(shows(&h, "Read plug.vbus"), "stacked, each trait open");
    click(&mut h, "Collapse all");
    h.run_steps(20);
    assert!(!shows(&h, "Read plug.vbus") && !shows(&h, "Read bank[0].threshold"));
    click(&mut h, "Expand all");
    h.run_steps(20);
    assert!(shows(&h, "Read plug.vbus") && shows(&h, "Read bank[0].threshold"));
}

#[test]
fn expand_all_opens_every_element_an_unrolled_array_has() {
    let bench = Bench::new(true);
    let mut h = bench.view();
    click(&mut h, "Unroll");
    h.run_steps(20);
    assert!(!shows(&h, "Read bank[1].threshold"), "unrolled, each trait folds");
    click(&mut h, "Expand all");
    h.run_steps(20);
    assert!(shows(&h, "Read bank[0].threshold") && shows(&h, "Read bank[1].threshold"));
}

#[test]
fn a_trait_folds_with_everything_below_it() {
    let device = FakePortwright::with_model(|model| {
        let mut plug: ApiItemOwned = model.root.items.iter().find(|item| item.ident == "plug").expect("plug").clone();
        plug.id.0 = 99;
        let store = model.traits.iter_mut().find_map(|level| match level {
            ApiLevelLocationOwned::InLine { level, .. } if level.trait_name == "StoreApi" => Some(level),
            _ => None,
        });
        store.expect("a store").items.push(plug);
    });
    let bench = Bench::with(true, device);
    let mut h = bench.view();
    assert!(shows(&h, "Read store.plug.vbus"));
    assert!(!shows(&h, "Collapse all in plug"), "a trait of no traits has its header alone");
    click_there(&mut h, "Collapse all in store");
    assert!(!shows(&h, "Read store.plug.vbus"));
    assert!(shows(&h, "Read plug.vbus"), "the other traits stay open");
    click_there(&mut h, "Expand all in store");
    assert!(shows(&h, "Read store.plug.vbus"));
}
