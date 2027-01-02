//! A request to the bus that may lose something waits for the person's answer in the tile itself (DEV-27), and the commands that
//! the panels of I2C run without one say in their button what they do.

use crate::Bench;
use crate::tile::{open, state};
use egui_kittest::kittest::Queryable as _;
use std::path::Path;
use sw_api::sw_api_types::Effects;
use sw_fake_device::{FakePortwright, I2cStep};
use sw_i2c::control::{BusRequest, FREE_PULSES};
use sw_panel_testkit::until;
use sw_session_host::SystemClock;
use sw_ui_testkit::asked::{AskedCall, asked_calls};

#[test]
fn clock_pulses_that_lose_data_ask_in_the_tile_and_go_once_after_the_yes() {
    let effects = Effects::OUTBOUND.union(Effects::DESTRUCTIVE);
    let bench = Bench::with(SystemClock::new(), FakePortwright::declaring(("I2c", "i2c_wiggle_clock"), effects));
    let bus = &bench.device.i2cs()[0];
    let mut h = open(&bench);
    assert!(state(&h).is_on(), "a bus is on from the start");
    let freed = || bus.steps().iter().filter(|step| **step == I2cStep::Free).count();

    h.state_mut().bus_mut().ask(BusRequest::Free(FREE_PULSES)).expect("room for one");
    until(&mut h, "the question", |h| h.query_by_label("Send it").is_some());
    h.get_by_label("Data on the device is lost.");
    assert_eq!(freed(), 0, "it waits");
    h.get_by_label("Cancel").click();
    until(&mut h, "the question goes", |h| h.query_by_label("Send it").is_none());
    assert_eq!(freed(), 0, "nothing was sent");

    let ticket = h.state_mut().bus_mut().ask(BusRequest::Free(FREE_PULSES)).expect("room for one");
    until(&mut h, "the next one asks again", |h| h.query_by_label("Send it").is_some());
    h.get_by_label("Send it").click();
    until(&mut h, "the answer", |h| h.state().bus().answer(ticket).is_some());
    assert_eq!(freed(), 1);
    assert!(h.query_by_label("Send it").is_none(), "one request asks once");
}

#[test]
fn what_runs_without_a_question_is_named_by_its_button() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    // the button Save beside the list
    let named = [AskedCall::new("on_pc.rs", "save_i2c_list")];
    assert_eq!(asked_calls(&src).expect("the sources are readable"), named);
}
