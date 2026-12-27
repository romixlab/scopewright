//! Pictures of the whole tile: light and dark, wide and narrow, before anything was done, off, stuck, and on with a
//! chip's registers.

use crate::{Bench, CHIP, MONITOR, Still, at, click, open, pick_register, shown, type_in, until_there};
use egui::{Theme, Vec2, vec2};
use egui_kittest::{Harness, SnapshotResults};
use sw_fake_device::I2cLine;
use sw_i2c::control::{self, BusRequest, SPEED_PRESET};
use sw_i2c_ui::BusTile;
use sw_panel_testkit::{until, until_some};

const WIDE: Vec2 = vec2(1100.0, 900.0);
const NARROW: Vec2 = vec2(480.0, 1300.0);

/// Compares the tile with the picture `name` in both themes.
fn pictures(h: &mut Harness<'_, BusTile>, name: &str) {
    for (theme, of) in [(Theme::Light, "light"), (Theme::Dark, "dark")] {
        h.ctx.set_theme(theme);
        h.run_steps(4);
        h.snapshot_options(format!("tile_{name}_{of}"), &sw_ui_testkit::snapshot_options());
    }
}

/// Asks the bus for `request` and draws until its answer came.
fn ask(h: &mut Harness<'_, BusTile>, request: BusRequest) {
    let ticket = h.state_mut().bus_mut().ask(request).expect("room for one");
    until(h, "the answer", |h| h.state().bus().answer(ticket).is_some());
}

/// Turns the bus on, scans it and shows a register of the battery monitor.
fn at_work(bench: &Bench, size: Vec2) -> Harness<'static, BusTile> {
    let mut h = open(bench, size);
    ask(&mut h, BusRequest::Configure(control::on(SPEED_PRESET, None)));
    ask(&mut h, BusRequest::Scan);
    let bus = h.state_mut().bus_mut();
    bus.change_file(|file| {
        let monitor = file.chip_mut(at(MONITOR));
        (monitor.name, monitor.map) = ("battery".to_owned(), Some("bq769x2".to_owned()));
        file.chip_mut(at(CHIP)).name = "motion".to_owned();
    })
    .expect("the file is read");
    bus.pick(Some(at(MONITOR)));
    until_there(&mut h, "Filter of the registers");
    pick_register(&mut h, "Cells", "Cell 1 Voltage");
    until_there(&mut h, "Read");
    click(&mut h, "Read");
    until(&mut h, "the value", |h| shown(h, "Raw value") == "0x0e74");
    until_there(&mut h, "Last 1: 0x08 W 14 R ×2");
    until(&mut h, "the file kept", |h| !h.state().bus().is_file_unkept());
    h
}

#[test]
fn the_tile_before_anything_was_done() {
    let bench = Bench::of(Still);
    bench.device.i2cs()[0].start_off();
    bench.device.i2cs()[0].set_level(0);
    let mut results = SnapshotResults::new();
    for (size, of) in [(WIDE, "wide"), (NARROW, "narrow")] {
        let mut h = open(&bench, size);
        until_there(&mut h, "Nothing was sent yet.");
        pictures(&mut h, &format!("empty_{of}"));
        results.extend(h.take_snapshot_results());
    }
}

#[test]
fn the_tile_of_a_bus_that_is_off_with_chips_of_the_project() {
    let bench = Bench::of(Still);
    bench.device.i2cs()[0].start_off();
    bench.device.i2cs()[0].set_level(3_300);
    let mut h = open(&bench, WIDE);
    let bus = h.state_mut().bus_mut();
    bus.change_file(|file| file.chip_mut(at(CHIP)).name = "motion".to_owned())
        .expect("the file is read");
    bus.pick(Some(at(CHIP)));
    until_there(&mut h, "Nothing was sent yet.");
    until(&mut h, "the file kept", |h| !h.state().bus().is_file_unkept());
    pictures(&mut h, "off_wide");
}

#[test]
fn the_tile_of_a_bus_with_a_line_held_low() {
    let bench = Bench::of(Still);
    let mut h = at_work(&bench, WIDE);
    bench.device.i2cs()[0].stick(I2cLine::Sda, true);
    ask(&mut h, BusRequest::Lines);
    pictures(&mut h, "stuck_wide");
}

#[test]
fn the_tile_at_work() {
    let bench = Bench::of(Still);
    let mut results = SnapshotResults::new();
    for (size, of) in [(WIDE, "wide"), (NARROW, "narrow")] {
        let mut h = at_work(&bench, size);
        pictures(&mut h, &format!("on_{of}"));
        results.extend(h.take_snapshot_results());
    }
}

#[test]
fn the_tile_with_chips_to_pick_and_saved_transactions() {
    let bench = Bench::of(Still);
    let mut results = SnapshotResults::new();
    for (size, of) in [(vec2(1100.0, 600.0), "wide"), (vec2(480.0, 700.0), "narrow")] {
        let mut h = open(&bench, size);
        ask(&mut h, BusRequest::Configure(control::on(SPEED_PRESET, None)));
        ask(&mut h, BusRequest::Scan);
        until_there(&mut h, "On the wires: 0x68");
        for chip in [MONITOR, CHIP].map(at) {
            until_some(&mut h, "what it may be", |h| h.state_mut().bus_mut().chips_at(chip).map(|_| ()));
        }
        if h.state().bus().file().is_some_and(|file| file.transactions.is_empty()) {
            type_in(&mut h, "Address of the transaction", "0x68");
            type_in(&mut h, "Bytes of the transaction", "75");
            click(&mut h, "Save this one");
            type_in(&mut h, "Name of saved 1", "WHO_AM_I");
            until(&mut h, "the file kept", |h| !h.state().bus().is_file_unkept());
        }
        // it also leaves the field of the name, whose cursor blinks
        click(&mut h, "Saved");
        until_there(&mut h, "Nothing is kept on this PC for this bus.");
        pictures(&mut h, &format!("chips_{of}"));
        results.extend(h.take_snapshot_results());
    }
}
