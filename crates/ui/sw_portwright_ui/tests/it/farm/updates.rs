//! Several dongles updated one after the other, with a fake updater in place of the real one.

use super::rack::{Rack, Window, click, has, is_off, point, serial, told};
use egui_kittest::kittest::Queryable as _;
use std::sync::Arc;
use sw_dfu::{FakeUpdater, Script, Step};
use sw_panel_testkit::shows;

/// A rack of `count` dongles, what updates them, and the farm once it knows the release.
fn updatable(count: usize) -> (Rack, Arc<FakeUpdater>, Window) {
    let rack = Rack::of(count);
    let updater = Arc::new(FakeUpdater::default());
    rack.commands.use_firmware_updater(updater.clone());
    let mut h = rack.live();
    rack.until(&mut h, "the release", |h| has(h, &format!("Update {count}")));
    (rack, updater, h)
}

/// Clicks the button for `count` dongles and waits until its question knows what they do.
fn ask(rack: &Rack, h: &mut Window, count: usize) {
    click(h, &format!("Update {count}"));
    rack.until(h, "what they drive", |h| has(h, "Update") && !is_off(h, "Update"));
}

#[test]
fn the_first_that_fails_stops_the_rest() {
    let (rack, updater, mut h) = updatable(4);
    updater.play_for(&serial(2), Script::FailsAt(Step::Write, "The bootloader stopped answering."));
    ask(&rack, &mut h, 4);
    assert!(shows(
        &h,
        "Writes firmware 0.25.0 to 4 dongles, one after the other. The first that fails stops the rest."
    ));
    assert!(shows(&h, "pw1 drives plug VBUS"), "it says what the update ends");
    assert!(updater.asked().is_empty(), "it asks first");
    click(&mut h, "Update");
    rack.until(&mut h, "the end", |h| shows(h, "Update: 2 of 4 dongles done"));
    rack.until(&mut h, "every outcome", |h| told(h, 3) == ["not started"]);
    assert_eq!([0, 1, 2].map(|index| told(&h, index).concat()), ["done", "done", "failed"]);
    assert!(shows(&h, "The bootloader stopped answering."));
    assert!(shows(&h, "the update goes on from the bootloader"), "it says what gets the dongle back");
    assert_eq!(updater.asked(), [0, 1, 2].map(serial));
}

#[test]
fn an_update_says_the_step_it_is_at_and_never_done_early() {
    let (rack, updater, mut h) = updatable(2);
    updater.play(Script::HoldsAt(Step::Back));
    ask(&rack, &mut h, 2);
    click(&mut h, "Update");
    rack.until(&mut h, "the step", |h| told(h, 0) == ["starts"]);
    assert_eq!(told(&h, 1), ["waits"]);
    assert!(is_off(&h, "Close"));
    assert!(shows(&h, "Update: 0 of 2 dongles done"));
    updater.play(Script::Works);
    rack.until(&mut h, "the end", |h| shows(h, "Update: 2 of 2 dongles done"));
}

#[test]
fn a_dongle_that_left_before_its_turn_stops_the_updates() {
    let (rack, updater, mut h) = updatable(3);
    ask(&rack, &mut h, 3);
    rack.unplug(1);
    rack.until(&mut h, "the loss", |h| told(h, 1) == ["left"]);
    click(&mut h, "Update");
    rack.until(&mut h, "the end", |h| shows(h, "Update: 1 of 3 dongles done") && told(h, 2) == ["not started"]);
    assert_eq!(told(&h, 1), ["left"]);
    assert_eq!(updater.asked(), [serial(0)]);
}

#[test]
fn without_an_updater_the_button_is_off_and_says_why() {
    let rack = Rack::of(2);
    let mut h = rack.live();
    rack.until(&mut h, "the button", |h| is_off(h, "Update 0"));
    let at = h.get_by_label("Update 0").rect().center();
    point(&mut h, at);
    assert!(shows(&h, "This session has no part that updates firmware."));
}
