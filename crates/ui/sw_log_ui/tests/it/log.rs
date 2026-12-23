//! The Log panel on the mock dongle.

use egui::vec2;
use egui_kittest::Harness;
use sw_log::log::{ENTRIES_MAX, FRAMES};
use sw_panel_testkit::{Bench, Opened, shows, snapshot_options, until};
use wire_weaver::prelude::MaxLen;
use ww_log::DefmtFramesOwned;
use ww_si::{Count, Second};

/// The dongle logs `bytes`.
fn log(bench: &Bench, bytes: &[u8]) {
    let frames = DefmtFramesOwned { bytes: MaxLen::new(bytes.to_vec()).expect("short frames") };
    bench.mock.feed(FRAMES, Some(Second::base(0.25)), &frames);
}

fn open(bench: &Bench) -> Harness<'static, Opened> {
    let mut h = bench.open("device-log", "device.log", vec2(420.0, 400.0));
    until(&mut h, "the dongle to be read", |h| shows(h, "Log: live"));
    h
}

#[test]
fn without_the_file_a_line_is_its_bytes_and_the_reason() {
    let bench = Bench::start();
    log(&bench, &[1, 10, 0x7a, 0]);
    let mut h = open(&bench);
    until(&mut h, "the line", |h| shows(h, "01 0a 7a 00 (the device's firmware file is not open)"));
    assert!(shows(&h, "0.250"));
    log(&bench, &[2, 10, 0x7a, 0]);
    until(&mut h, "the next line", |h| shows(h, "02 0a 7a 00"));
    h.snapshot_options("log", &snapshot_options());
}

#[test]
fn it_says_where_and_how_many_lines_were_lost() {
    let bench = Bench::start();
    log(&bench, &[1, 0]);
    bench.mock.lose(FRAMES, Count::new(3));
    log(&bench, &[2, 0]);
    let mut h = open(&bench);
    until(&mut h, "the gap", |h| shows(h, "lost here: 3"));
    assert!(shows(&h, "Lost on the way: 3."));
}

#[test]
fn it_says_that_older_lines_went() {
    let bench = Bench::start();
    log(&bench, &[1, 0]);
    let mut h = open(&bench);
    until(&mut h, "the line", |h| shows(h, "01 00"));
    for _ in 0..ENTRIES_MAX {
        log(&bench, &[2, 0]);
    }
    until(&mut h, "the count", |h| shows(h, "Older ones let go: 1."));
}

#[test]
fn a_dongle_that_sends_no_lines_says_why() {
    let bench = Bench::start();
    let mut h = open(&bench);
    until(&mut h, "the reason", |h| shows(h, "The device sends no lines:"));
}

#[test]
fn the_lines_stay_when_the_dongle_leaves() {
    let bench = Bench::start();
    log(&bench, &[1, 0]);
    let mut h = open(&bench);
    until(&mut h, "the line", |h| shows(h, "01 00"));
    bench.unplug();
    until(&mut h, "the dongle to be gone", |h| shows(h, "Not connected."));
    assert!(shows(&h, "01 00"));
}
