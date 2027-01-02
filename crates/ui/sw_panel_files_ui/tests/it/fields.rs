//! A field of a value that is a struct is shown and charted by itself, and so is a value that the device does not let be observed.

use crate::bench::{PATH, is_off, open, put};
use sw_panel_testkit::{Bench, Opened, shows, texts, until};
use ww_si::{Ampere, Millis, Volt};

/// A panel of the dongle, whose meter gives the voltage and the current in one reading.
const METER: &str = r#"panel meter title="Meter" words=1 {
    uses {
        device portwright0 api="portwright_api" help="The dongle that powers the board"
    }
    reading amps of="portwright0.meter.reading.current" label="Current" digits=3 warn-above=(mA)100
    chart course of="portwright0.meter.reading.current" span=(s)30 label="Course"
    chart plug of="portwright0.meter.vbus_plug" label="At the plug"
    reading none of="portwright0.meter.reading.power" label="Power"
    field band to="portwright0.meter.deadband.current" label="Deadband"
}
"#;

/// The dongle measures `milli` mA at 5 V, with [METER] in the project.
fn bench(milli: f32) -> Bench {
    let bench = Bench::start();
    measure(&bench, milli);
    put(&bench, PATH, METER);
    bench
}

fn measure(bench: &Bench, milli: f32) {
    bench.mock.with(move |state| {
        state.reading.vbus_in = Volt::base(5.0_f32);
        state.reading.current = Ampere::base(milli / 1_000.0);
    });
    bench.mock.advance(Millis::new(100));
}

/// What the lane `name` says.
fn lane(h: &egui_kittest::Harness<'_, Opened>, name: &str) -> Option<String> {
    texts(h).into_iter().find_map(|line| line.strip_prefix(name)?.strip_prefix(": ").map(str::to_owned))
}

#[test]
fn a_field_of_a_struct_has_a_reading_and_a_chart() {
    let bench = bench(120.0);
    let mut h = open(&bench);
    until(&mut h, "the current", |h| shows(h, "Current: 0.120 A"));
    until(&mut h, "its chart", |h| lane(h, "Course (course)").is_some_and(|said| said.starts_with("120")));
    measure(&bench, 80.0);
    until(&mut h, "the next current", |h| shows(h, "Current: 0.0800 A"));
}

/// The chart said that the dongle has no such value to draw over time.
#[test]
fn a_value_that_is_only_read_has_a_chart() {
    let bench = bench(120.0);
    let mut h = open(&bench);
    until(&mut h, "the voltage at the plug", |h| {
        lane(h, "At the plug (plug)").is_some_and(|said| said.contains('V') && said.contains(", "))
    });
    assert!(!shows(&h, "to draw over time"));
}

#[test]
fn a_field_that_is_not_there_and_one_to_be_set_say_why() {
    let bench = bench(120.0);
    let mut h = open(&bench);
    until(&mut h, "the missing field", |h| shows(h, "Power: meter.reading has no field power"));
    assert!(shows(&h, "Deadband: current is a field of meter.deadband, and a panel sets a whole value only"));
    assert!(is_off(&h, "Deadband"));
}
