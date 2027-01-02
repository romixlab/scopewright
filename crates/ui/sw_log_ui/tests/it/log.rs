//! The Log panel on the mock dongle.

use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use sw_log::fixture::elf;
use sw_log::log::{ENTRIES_MAX, FRAMES, INFO};
use sw_log_ui::pick::{Chosen, Picked, Picker, use_picker};
use sw_panel_testkit::{Bench, Opened, shows, snapshot_options, until};
use wire_weaver::prelude::MaxLen;
use ww_log::{DefmtEncoding, DefmtFramesOwned, DefmtInfoOwned};
use ww_si::{Count, Second};

/// The dongle logs `bytes`.
pub(crate) fn log(bench: &Bench, bytes: &[u8]) {
    let frames = DefmtFramesOwned { bytes: MaxLen::new(bytes.to_vec()).expect("short frames") };
    bench.mock.feed(FRAMES, Some(Second::base(0.25)), &frames);
}

pub(crate) fn open(bench: &Bench) -> Harness<'static, Opened> {
    let mut h = bench.open("device-log", "device.log", vec2(420.0, 400.0));
    until(&mut h, "the dongle to be read", |h| shows(h, "portwright0: live"));
    h
}

/// The person picks this file.
pub(crate) struct Picks(pub(crate) PathBuf);

impl Picker for Picks {
    fn pick(&self) -> Picked {
        Box::pin(std::future::ready(Ok(Some(Chosen::Path(self.0.clone())))))
    }
}

#[test]
fn without_the_file_a_line_is_its_bytes_and_the_reason_stands_once() {
    let bench = Bench::start();
    log(&bench, &[1, 10, 0x7a, 0]);
    let mut h = open(&bench);
    until(&mut h, "the line", |h| shows(h, "01 0a 7a 00"));
    assert!(shows(&h, "Not open. A line is shown as its bytes until it is."));
    assert!(!shows(&h, "01 0a 7a 00 ("), "the line does not repeat the reason");
    until(&mut h, "Open file to be ready", |h| !h.get_by_label("Open file").accesskit_node().is_disabled());
    assert!(shows(&h, "0.250"));
    log(&bench, &[2, 10, 0x7a, 0]);
    until(&mut h, "the next line", |h| shows(h, "02 0a 7a 00"));
    h.snapshot_options("log", &snapshot_options());
}

#[test]
fn the_picked_file_gives_the_lines_their_words() {
    let bench = Bench::start();
    let build_id = MaxLen::new(vec![7; 20]).expect("a short build id");
    bench.mock.answer(INFO, &DefmtInfoOwned { encoding: DefmtEncoding::Raw, build_id });
    log(&bench, &[1, 0, 10, 0, 0, 0, 2, 0, 3, 0]);
    let entries = [
        ("defmt_info", "sample {=u32}"),
        ("defmt_warn", "hub silent"),
        ("defmt_error", "HardFault"),
    ];
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("sw_log_ui.elf");
    std::fs::write(&path, elf(&[7; 20], "raw", &entries).expect("the file is made")).expect("the file is written");

    let mut h = open(&bench);
    until(&mut h, "the bytes", |h| shows(h, "01 00 0a 00 00 00 02 00 03 00"));
    use_picker(&h.ctx, Arc::new(Picks(path)));
    until(&mut h, "Open file to be ready", |h| !h.get_by_label("Open file").accesskit_node().is_disabled());
    h.get_by_label("Open file").click();
    until(&mut h, "the words", |h| shows(h, "sample 10"));
    until(&mut h, "what was done", |h| shows(h, "The lines are read with sw_log_ui.elf."));
    assert!(shows(&h, "hub silent") && shows(&h, "HardFault"));
    assert!(shows(&h, "The same build as the device runs."));
    assert!(shows(&h, "Opened by hand."));
    h.remove_cursor();
    h.step();
    h.snapshot_options("log_open", &snapshot_options());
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
