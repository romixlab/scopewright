//! What a panel of 100 quiet parts costs a frame.

use crate::bench::{Window, open, with_supply};
use std::fmt::Write as _;
use std::time::{Duration, Instant};
use sw_panel_testkit::{shows, until};

/// The aim for 100 parts whose values do not change.
const AIM: Duration = Duration::from_micros(500);
/// How many frames are measured.
const FRAMES: usize = 400;

/// A panel with `readings` readings.
fn panel(readings: u16) -> String {
    let mut text = "panel many title=\"Many\" words=1 {\n    uses {\n        device psu api=\"sw_fake_device\"\n    }\n".to_owned();
    for number in 0..readings {
        writeln!(text, "    reading r{number} of=\"psu.output.measured_voltage\" label=\"Value {number}\"").expect("a text grows");
    }
    text + "}\n"
}

/// The middle of the times of many quiet frames of a panel with `readings` readings.
fn quiet_frame(readings: u16) -> Duration {
    let (bench, _supply) = with_supply("psu", &panel(readings));
    let mut h: Window = open(&bench);
    until(&mut h, "the last value", |h| shows(h, &format!("Value {}: 0.000 V", readings - 1)));
    h.run_steps(20);
    let frame = |_| {
        let began = Instant::now();
        h.step();
        began.elapsed()
    };
    let mut times: Vec<Duration> = (0..FRAMES).map(frame).collect();
    times.sort_unstable();
    times[FRAMES / 2]
}

#[test]
#[ignore = "measures time, so a busy PC can fail it: run it alone, in a release build"]
fn a_hundred_quiet_parts_cost_half_a_millisecond() {
    let (one, many) = (quiet_frame(1), quiet_frame(101));
    let cost = many.saturating_sub(one);
    assert!(cost <= AIM, "100 parts cost {cost:?} a frame, the aim is {AIM:?}");
}
