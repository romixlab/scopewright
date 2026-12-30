//! The API loaded in a mount slot of the device (DEV-40): shown under its slot and used as the device's own; when it
//! goes, comes back or changes, only its part of the tree follows.

use crate::{Bench, View, click, disabled, type_in};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use std::sync::Arc;
use sw_fake_device::{FakeBox, FakeModule};

/// The role the fake hub names the box by.
const BOX: &str = "box0";

/// The box plugged into the hub of `bench` and connected as [BOX], its slots empty.
fn plugged(bench: &Bench) -> Arc<FakeBox> {
    let device = Arc::new(FakeBox::new());
    let key = bench.hub.plug("box", "1A2B", device.clone());
    for (path, slot) in device.slots() {
        bench.hub.fill_slot(&key, &path, slot);
    }
    bench.connect_to(BOX);
    device
}

/// A box, its slot `hub` holding the first version of the module, and the view of it.
fn loaded() -> (Bench, Arc<FakeBox>, Arc<FakeModule>, Harness<'static, View>) {
    let bench = Bench::new(false);
    let device = plugged(&bench);
    let cast = FakeModule::cast();
    device.hub().mount(cast.clone());
    let h = bench.view_of(BOX);
    (bench, device, cast, h)
}

fn shows(h: &Harness<'_, View>, label: &str) -> bool {
    h.query_by_label(label).is_some()
}

/// Lets a change of a slot reach the view.
fn follow(h: &mut Harness<'_, View>) {
    h.run_steps(20);
}

/// How many items of the stream `named` the view counts.
fn items(h: &Harness<'_, View>, named: &str) -> String {
    h.get_by_label(&format!("Items of {named}")).accesskit_node().value().unwrap_or_default()
}

/// What the field `label` holds.
fn held(h: &Harness<'_, View>, label: &str) -> String {
    h.get_by_label(label).accesskit_node().value().unwrap_or_default()
}

#[test]
fn an_empty_slot_says_so_and_shows_what_is_loaded_later() {
    let bench = Bench::new(false);
    let device = plugged(&bench);
    let mut h = bench.view_of(BOX);
    assert_eq!(h.query_all_by_label("empty").count(), 3, "the hub's and the two of `ext`");
    h.get_by_label("left");
    h.get_by_label("right");

    device.ext()[0].mount(FakeModule::cast());
    follow(&mut h);
    assert_eq!(h.query_all_by_label("empty").count(), 2);
    h.get_by_label("fake_cast 1.0.0");
    h.get_by_label("Read ext.left.gain");
}

#[test]
fn a_module_is_read_written_and_called_in_its_slot() {
    let (_bench, _device, cast, mut h) = loaded();
    h.get_by_label("fake_cast 1.0.0");
    type_in(&mut h, "Value of hub.gain", "700");
    click(&mut h, "Write hub.gain");
    assert_eq!(cast.value(), 700);
    h.get_by_label("written");
    click(&mut h, "Read hub.gain");
    h.get_by_label("700");
    type_in(&mut h, "title of hub.play", "3");
    click(&mut h, "Call hub.play");
    assert_eq!(cast.played(), Some(3));
}

#[test]
fn a_call_that_loses_something_asks_in_a_slot_too() {
    let (_bench, _device, cast, mut h) = loaded();
    click(&mut h, "Call hub.erase");
    h.run_steps(60);
    assert!(!cast.is_erased(), "held");
    click(&mut h, "Run hub.erase");
    h.run_steps(60);
    assert!(cast.is_erased());
}

#[test]
fn a_stream_of_a_module_is_watched() {
    let (_bench, _device, cast, mut h) = loaded();
    click(&mut h, "Watch hub.beats");
    assert_eq!(items(&h, "hub.beats"), "1 items");
    cast.beat(41);
    follow(&mut h);
    assert_eq!(items(&h, "hub.beats"), "2 items");
    h.get_by_label("41");
}

#[test]
fn a_module_that_goes_ends_its_stream_with_why_and_leaves_its_tree_off() {
    let (_bench, device, _cast, mut h) = loaded();
    click(&mut h, "Watch hub.beats");
    device.hub().unmount();
    follow(&mut h);
    h.get_by_label("fake_cast 1.0.0 is gone");
    h.get_by_label("What was under way here ended: fake_cast 1.0.0 is no longer in its slot of the device");
    for control in ["Read hub.gain", "Write hub.gain", "Call hub.play", "Watch hub.beats"] {
        assert!(disabled(&h, control), "{control} is off");
    }
    assert!(!disabled(&h, "Read lamp"), "the device's own stay on");
}

#[test]
fn the_same_module_back_has_its_edits() {
    let (_bench, device, cast, mut h) = loaded();
    type_in(&mut h, "Value of hub.gain", "700");
    device.hub().unmount();
    follow(&mut h);
    device.hub().mount(cast.clone());
    follow(&mut h);
    assert!(!shows(&h, "fake_cast 1.0.0 is gone"));
    assert_eq!(held(&h, "Value of hub.gain"), "700");
    click(&mut h, "Write hub.gain");
    assert_eq!(cast.value(), 700);
}

#[test]
fn another_version_starts_anew_and_gets_nothing_of_the_old_one() {
    let (_bench, device, cast, mut h) = loaded();
    type_in(&mut h, "Value of hub.gain", "700");
    click(&mut h, "Watch hub.beats");
    let tone = FakeModule::tone();
    device.hub().mount(tone.clone());
    follow(&mut h);
    h.get_by_label("fake_cast 2.0.0");
    h.get_by_label("What was under way here ended: fake_cast 1.0.0 was replaced by fake_cast 2.0.0 in its slot");
    assert!(!shows(&h, "Read hub.gain") && !shows(&h, "Call hub.play"));
    assert!(!shows(&h, "Items of hub.beats"), "the watch was of the old one");
    // it has the id `gain` had
    assert_eq!(held(&h, "Value of hub.tone"), "0", "the edit was of the old one");
    assert_eq!((cast.value(), tone.value()), (0, 0));
    click(&mut h, "Watch hub.beats");
    assert_eq!(items(&h, "hub.beats"), "1 items");
}

#[test]
fn a_question_for_a_module_goes_with_it() {
    let (_bench, device, cast, mut h) = loaded();
    click(&mut h, "Call hub.erase");
    h.run_steps(60);
    h.get_by_label("Run hub.erase");
    let tone = FakeModule::tone();
    device.hub().mount(tone.clone());
    h.run_steps(60);
    assert!(!shows(&h, "Run hub.erase") && !shows(&h, "Run hub.wipe"));
    assert!(!cast.is_erased() && !tone.is_erased(), "neither forgot a thing");
}

#[test]
fn the_rest_of_the_tree_keeps_its_folds_edits_and_streams() {
    let (_bench, device, _cast, mut h) = loaded();
    device.ext()[0].mount(FakeModule::cast());
    follow(&mut h);
    type_in(&mut h, "Value of lamp", "5");
    type_in(&mut h, "Value of ext.left.gain", "9");
    click(&mut h, "Watch beats");
    click(&mut h, "Watch ext.left.beats");
    device.hub().mount(FakeModule::tone());
    follow(&mut h);
    device.beat(3);
    follow(&mut h);
    assert_eq!(items(&h, "beats"), "2 items", "it went on");
    assert_eq!(items(&h, "ext.left.beats"), "1 items");
    assert_eq!(held(&h, "Value of lamp"), "5");
    assert_eq!(held(&h, "Value of ext.left.gain"), "9");
    click(&mut h, "Write lamp");
    assert_eq!(device.lamp(), 5);
}

#[test]
fn a_slot_folds_with_the_tree() {
    let (_bench, _device, _cast, mut h) = loaded();
    assert!(shows(&h, "Read hub.gain"));
    click(&mut h, "Collapse all");
    follow(&mut h);
    assert!(!shows(&h, "Read hub.gain"));
    click(&mut h, "Expand all");
    follow(&mut h);
    assert!(shows(&h, "Read hub.gain"));
}

#[test]
fn a_device_without_slots_has_none_in_its_view() {
    let bench = Bench::new(true);
    let h = bench.view();
    for label in ["empty", "reading what is loaded", "no slots", "not reached"] {
        assert!(!shows(&h, label), "{label}");
    }
    assert!(h.query_by_label_contains("Slots not reached").is_none());
}
