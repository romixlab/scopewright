//! The Meter panel: it shows what the dongle measures and asks it for what the person clicks.

use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use futures_lite::StreamExt as _;
use futures_lite::future::block_on;
use portwright_api::{Ampere, MeterReading, Volt};
use sw_panel_testkit::{Bench, Opened, ROLE, shows, snapshot_options, until};
use sw_portwright::meter::Meter;
use sw_tree::{Change, Device, Live, live};
use wire_weaver::call::ItemStream;
use wire_weaver::observe::ObserveMode;
use ww_si::{Micros, Millis};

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
    until(&mut h, "the question in view", |h| {
        h.query_by_label("Send it").is_some_and(|send| send.rect().bottom() <= 500.0)
    });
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

/// What reaches the charts while others come and go who want every sample of the meter, as a recording and the level of
/// its input do: the model never starts anew, and the charts hold all 8 s.
#[test]
fn the_charts_go_on_while_others_follow_every_sample() {
    let bench = Bench::start();
    let device = block_on(Device::reach(bench.commands.caller(), ROLE.to_owned()))
        .expect("reads")
        .expect("connected");
    let mut changes: ItemStream<Change> = Box::pin(live::changes::<Meter>(device.clone()).map(Ok));
    let (mut live, mut starts, mut last, mut back) = (Live::<Meter>::default(), 0, 0.0, Vec::new());
    let mut other = None;
    for step in 1..=100_u8 {
        // the other comes, stays for half a second and goes, eight times
        other = match step % 12 {
            0 => {
                let every = ObserveMode::Samples { every: Micros::new(0), max_age: Micros::new(100_000) };
                Some(block_on(device.follow("meter", &["reading"], every)).expect("the meter gives samples"))
            }
            5 => None,
            _ => other,
        };
        let amps = f32::from(step) / 100.0;
        measure(&bench, amps);
        while live.model.reading.as_ref().is_none_or(|reading| reading.current != Ampere::base(amps)) {
            let change = bench.mock.next(&mut changes);
            match &change {
                Change::Up => starts += 1,
                Change::Value(value) if value.name == "meter.reading" => {
                    let at = value.at.expect("the dongle says when").to_f64();
                    if at < last {
                        back.push((step, last - at));
                    }
                    last = at;
                }
                _ => {}
            }
            live.take(change);
        }
    }
    drop(other);
    let trace = live.model.trace.current();
    let told = format!("{starts} starts, steps back in time (step, seconds): {back:?}, charts: {trace:?}");
    assert_eq!(starts, 1, "{told}");
    // 10 s went by, 0.01 A more each 0.1 s, so 8 s ago it was about 0.2 A
    assert!((0.15..0.25).contains(&trace[0]), "{told}");
    assert!(trace.is_sorted(), "{told}");
}
