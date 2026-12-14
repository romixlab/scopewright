//! Dedicated views: opened from a trait's menu or all at once, each through `layouts.open_widget`.

use crate::{BANK_VIEW, Bench, click};

#[test]
fn a_trait_with_a_dedicated_view_opens_it_from_its_menu() {
    let bench = Bench::new(true);
    let mut h = bench.view();
    click(&mut h, "Dedicated views of bank[0]");
    click(&mut h, "Open dedicated view");
    assert_eq!(bench.widgets(), [(BANK_VIEW.to_owned(), "bank[0]".to_owned())]);
}

#[test]
fn every_element_of_an_array_opens_its_view() {
    let bench = Bench::new(true);
    let mut h = bench.view();
    click(&mut h, "Dedicated views of bank[0]");
    click(&mut h, "Open dedicated view for all items");
    let opened = [
        (BANK_VIEW.to_owned(), "bank[0]".to_owned()),
        (BANK_VIEW.to_owned(), "bank[1]".to_owned()),
    ];
    assert_eq!(bench.widgets(), opened);
}

#[test]
fn open_all_opens_a_view_for_every_place_of_a_known_trait() {
    let bench = Bench::new(true);
    let mut h = bench.view();
    click(&mut h, "Open all dedicated views");
    h.run_steps(6);
    let opened = [
        (BANK_VIEW.to_owned(), "bank[0]".to_owned()),
        (BANK_VIEW.to_owned(), "bank[1]".to_owned()),
    ];
    assert_eq!(bench.widgets(), opened);
}
