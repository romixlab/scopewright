//! The Meter panel: it shows what the dongle measures and asks it for what the person clicks.

use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use portwright_api::{Ampere, MeterReading, Volt};
use sw_panel_testkit::{Bench, Opened, shows, snapshot_options, until};
use ww_si::Millis;

fn open(bench: &Bench) -> Harness<'static, Opened> {
    let mut h = bench.open("portwright-meter", "meter", vec2(420.0, 500.0));
    until(&mut h, "the averaging window", |h| shows(h, "Averaging window: 10.0 ms"));
    h
}

/// The dongle measures `amps` at 5 V from now on.
fn measure(bench: &Bench, amps: f32) {
    bench.mock.with(move |state| {
        state.reading = MeterReading { vbus_in: Volt::base(5.0), current: Ampere::base(amps) };
    });
    bench.mock.advance(Millis::new(100));
}

#[test]
fn it_follows_what_the_dongle_measures() {
    let bench = Bench::start();
    let mut h = open(&bench);
    measure(&bench, 0.12);
    until(&mut h, "the current", |h| shows(h, "current: 120"));
    assert!(shows(&h, "power: 600"));
    measure(&bench, -0.25);
    until(&mut h, "the back flow", |h| shows(h, "The device feeds the computer."));
    h.snapshot_options("meter", &snapshot_options());
}

#[test]
fn reset_starts_the_totals_anew() {
    let bench = Bench::start();
    bench.mock.with(|state| state.totals.charge = ww_si::Coulomb::base(3.6));
    let mut h = open(&bench);
    until(&mut h, "the charge", |h| shows(h, "charge: 1.00 mAh"));
    h.get_by_label("Reset").click();
    until(&mut h, "the question", |h| shows(h, "Send it"));
    // the question scrolls into the window in the frame after its first one
    h.step();
    h.get_by_label("Send it").click();
    until(&mut h, "the answer", |h| shows(h, "The totals start at zero."));
    // the dongle sends a change of the totals once its clock has moved on
    bench.mock.advance(Millis::new(100));
    until(&mut h, "no charge", |h| shows(h, "charge: 0.00 mAh"));
}

#[test]
fn it_keeps_the_last_values_of_a_dongle_that_left() {
    let bench = Bench::start();
    let mut h = open(&bench);
    bench.unplug();
    until(&mut h, "the dongle to be gone", |h| shows(h, "Not connected."));
    assert!(shows(&h, "Averaging window: 10.0 ms"));
    bench.plug();
    until(&mut h, "the dongle to be back", |h| !shows(h, "Not connected."));
}
