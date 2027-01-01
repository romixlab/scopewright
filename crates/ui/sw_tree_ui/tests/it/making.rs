//! "Make a panel": the ticked items become a panel file of the project, and its tile opens.

use crate::{Bench, PANEL_FILE, ROLE, View, click, disabled, scroll_to, type_in};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use futures_lite::future::block_on;
use sw_api::sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned};
use sw_api::sw_data_api::{Data as _, PartContentOwned, PartWanted};
use sw_panel_files::file::PanelFile;
use sw_panel_files::{UseKindOwned, UseOwned};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_si::Bytes;

const MADE: &str = "files/panels/bench-3.kdl";

/// The bytes of the made panel; `None` without one.
fn file(bench: &Bench) -> Option<Vec<u8>> {
    let path = DataPathOwned(MaxLen::new(MADE.to_owned()).expect("short"));
    let at = DataRefOwned { place: DataPlaceOwned::Project, path };
    let wanted = PartWanted::BytesFrom(Bytes::new(0));
    let part = block_on(bench.api.data().read_file(&CallContext::local(), at, wanted)).ok()?;
    match part.content {
        PartContentOwned::Bytes(bytes) => Some(bytes.into_inner()),
        PartContentOwned::Text(text) => Some(text.into_inner().into_bytes()),
        PartContentOwned::Unknown(_) => None,
    }
}

/// Opens the list, names the panel and ticks whether VBUS is on.
fn choose(h: &mut Harness<'_, View>) {
    click(h, "Make a panel");
    type_in(h, "Name", "Bench 3");
    click(h, "plug: 0 of 4 items ticked");
    h.run_steps(20);
    click(h, "Put plug.vbus in the panel");
}

/// Makes the panel, and draws until that ended.
fn make(h: &mut Harness<'_, View>) {
    click(h, "Make the panel");
    h.run_steps(20);
}

#[test]
fn the_ticked_items_become_a_panel_that_opens() {
    let bench = Bench::new(true);
    let mut h = bench.view();
    choose(&mut h);
    click(&mut h, "Put plug.current in the panel");
    make(&mut h);
    let mut panel = PanelFile::default();
    let text = file(&bench).expect("the file is in the project");
    assert!(panel.take(&text), "{:?}", panel.trouble());
    let panel = panel.panel().expect("it is good");
    assert_eq!(panel.title, "Bench 3");
    let labels: Vec<&str> = panel.nodes.iter().map(|node| node.label.as_str()).collect();
    assert_eq!(labels, ["Plug", "", "Vbus", "Current"], "a section for the group, and its grid");
    let uses_the_supply = |entry: &UseOwned| matches!(&entry.kind, UseKindOwned::Device { api } if api.as_str() == "sw_fake_device");
    assert!(panel.uses.iter().any(uses_the_supply), "{:?}", panel.uses);
    let kinds: Vec<String> = bench.widgets().into_iter().map(|(kind, _)| kind).collect();
    assert_eq!(kinds, [PANEL_FILE], "its tile opens");
    let told = sw_panels::take_made(&h.ctx, MADE).expect("the tile opens unlocked");
    assert_eq!(told.role, ROLE);
    assert!(h.query_by_label("Make the panel").is_none(), "the list closes");
}

#[test]
fn a_panel_that_exists_is_not_written_over() {
    let bench = Bench::new(true);
    let mut h = bench.view();
    choose(&mut h);
    make(&mut h);
    let first = file(&bench).expect("the file is in the project");
    sw_panels::take_made(&h.ctx, MADE);
    choose(&mut h);
    click(&mut h, "Put plug.current in the panel");
    make(&mut h);
    assert!(h.query_by_label_contains("No panel was made at files/panels/bench-3.kdl").is_some());
    assert_eq!(file(&bench), Some(first));
    assert_eq!(bench.widgets().len(), 1, "no other tile opens");
    assert_eq!(sw_panels::take_made(&h.ctx, MADE), None, "the panel that is there stays locked");
}

#[test]
fn the_next_list_is_folded_as_the_first_was() {
    let bench = Bench::new(true);
    let mut h = bench.view();
    choose(&mut h);
    assert!(h.query_by_label("Put plug.vbus in the panel").is_some());
    make(&mut h);
    click(&mut h, "Make a panel");
    h.run_steps(20);
    assert!(h.query_by_label("plug: 0 of 4 items ticked").is_some(), "no item is ticked");
    assert!(h.query_by_label("Put plug.vbus in the panel").is_none(), "its group is folded");
}

#[test]
fn what_cannot_be_made_is_off() {
    let bench = Bench::new(true);
    let mut h = bench.view();
    click(&mut h, "Make a panel");
    assert!(disabled(&h, "Make the panel"), "no item is ticked");
    click(&mut h, "plug: 0 of 4 items ticked");
    h.run_steps(20);
    scroll_to(&mut h, "Put plug.vbus_cycle in the panel");
    assert!(disabled(&h, "Put plug.vbus_cycle in the panel"), "a button calls without arguments");
    click(&mut h, "Put plug.vbus in the panel");
    assert!(!disabled(&h, "Make the panel"));
    type_in(&mut h, "Name", "-");
    h.run_steps(2);
    assert!(disabled(&h, "Make the panel"), "a name without a letter gives no file");
    assert_eq!(file(&bench), None);
}
