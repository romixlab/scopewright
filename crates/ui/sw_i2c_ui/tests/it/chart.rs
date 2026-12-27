//! A register read on a timer, in the tile over the fake bus (I2C-6): opening a project starts none, a click starts
//! one, its values show as a chart, and a read without an answer is a gap. Each wait is for what the window shows, never
//! for a time.

use crate::{BUS, Bench, CHIP, MONITOR, ROLE};
use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use futures_lite::future::block_on;
use sw_api::sw_api_types::SourceRefOwned;
use sw_api::sw_capture_api::Capture as _;
use sw_api::sw_session_api::{Inputs as _, Session as _};
use sw_api::sw_view_api::View as _;
use sw_i2c::bench::{BusChip, RegisterTimer};
use sw_i2c::control::{self, BusRequest, SPEED_PRESET};
use sw_i2c_ui::{BusState, BusTile};
use sw_panel_testkit::until;
use sw_panels::PanelApi;
use sw_regmap::RegisterWidth;
use ve_basics::calls::im_promise::{Runtime, Settings as PromiseSettings, Wake};
use ww_si::Millis;

/// A register of the battery monitor that reads as a number.
const CELL: &str = "Cell 1 Voltage";
/// What the button that reads [CELL] on its timer is named.
const START: &str = "Read Cell 1 Voltage again";
/// How the list names [CELL] while its timer is stopped.
const STOPPED: &str = "Cell 1 Voltage, every 20 ms: stopped";
/// An address with no chip.
const NOBODY: u8 = 0x50;

/// The tile of [BUS], its bus off, with the chip at `address` picked. The project knows it as a battery monitor whose
/// [CELL] was read every 20 ms.
fn tile(bench: &Bench, address: u8) -> Harness<'static, BusTile> {
    let bus = &bench.device.i2cs()[0];
    bus.start_off();
    bus.set_level(3_300);
    let (runtime, manual) = Runtime::manual(Wake::None, PromiseSettings::default());
    let pins = PanelApi::on(&bench.commands, runtime.clone());
    let tile = BusTile::new(bench.api.clone().promises(runtime), pins, ROLE, BUS).expect("a bus");
    let mut h = sw_ui_testkit::settled(vec2(760.0, 1600.0), manual, BusTile::ui, tile);
    until(&mut h, "the bus and its file", |h| {
        h.state().bus().state() != BusState::Reading && h.state().bus().file().is_some()
    });
    let known = h.state_mut().bus_mut().change_file(|file| {
        file.chips.push(BusChip {
            address,
            name: String::new(),
            map: Some("bq769x2".to_owned()),
            width: RegisterWidth::One,
        });
        file.timers.push(RegisterTimer { address, register: CELL.to_owned(), every: Millis::new(20) });
    });
    known.expect("the file is read");
    h.state_mut().bus_mut().pick(Some(address));
    until(&mut h, "the timer the project knows", |h| h.query_by_label(STOPPED).is_some());
    h
}

/// Turns the bus on.
fn turn_on(h: &mut Harness<'_, BusTile>) {
    let on = BusRequest::Configure(control::on(SPEED_PRESET, None));
    h.state_mut().bus_mut().ask(on).expect("room for one");
    until(h, "the bus on", |h| h.state().bus().state().is_on());
}

/// Clicks the control `label` once it can be used.
fn click(h: &mut Harness<'_, BusTile>, label: &str) {
    until(h, label, |h| h.query_by_label(label).is_some_and(|node| !node.accesskit_node().is_disabled()));
    // a register can stand below the edge of its list
    h.get_by_label(label).scroll_to_me();
    h.run_steps(4);
    h.get_by_label(label).click();
}

/// The sources recorded now.
fn recorded(bench: &Bench) -> Vec<SourceRefOwned> {
    block_on(bench.api.capture().recorded(&bench.api.cx())).expect("listed").into_inner()
}

#[test]
fn opening_a_project_starts_no_timer() {
    let bench = Bench::new();
    let mut h = tile(&bench, MONITOR);
    assert!(h.get_by_label(START).accesskit_node().is_disabled(), "the bus is off");
    assert_eq!(bench.device.i2cs()[0].steps(), [], "nothing was asked of the bus");

    turn_on(&mut h);
    until(&mut h, "a timer that can start", |h| !h.get_by_label(START).accesskit_node().is_disabled());
    assert_eq!(recorded(&bench), [], "a bus that is on starts none either");
}

#[test]
fn a_started_register_shows_its_values_and_stops_for_everybody() {
    let bench = Bench::new();
    let mut h = tile(&bench, MONITOR);
    turn_on(&mut h);
    click(&mut h, START);
    until(&mut h, "the lowest and the highest value", |h| h.query_by_label("3.700 to 3.700 V").is_some());
    assert!(h.query_by_label(STOPPED).is_none(), "it is read now");
    assert!(h.query_by_label("−60 s").is_some(), "over the last minute");

    let lanes = recorded(&bench);
    let paths: Vec<_> = lanes.iter().map(|lane| lane.path.as_str()).collect();
    assert!(paths.contains(&"i2c[0].0x08.Cell 1 Voltage"), "{paths:?}");

    // as an agent or another tile would stop it
    let lane = lanes.into_iter().find(|lane| lane.path.ends_with(CELL)).expect("recorded");
    block_on(bench.api.session().inputs().unwatch(&bench.api.cx(), lane)).expect("stopped");
    until(&mut h, "the timer stopped", |h| h.query_by_label(STOPPED).is_some());
}

#[test]
fn the_lanes_show_on_the_timeline() {
    let bench = Bench::new();
    let mut h = tile(&bench, MONITOR);
    let view = || block_on(bench.api.view().get(&bench.api.cx())).expect("the view");
    let before = view();
    turn_on(&mut h);
    click(&mut h, START);
    click(&mut h, "Show on the timeline");
    until(&mut h, "the view moved", |_| view() != before);
}

#[test]
fn a_chip_that_does_not_answer_leaves_no_value() {
    let bench = Bench::new();
    let mut h = tile(&bench, NOBODY);
    turn_on(&mut h);
    click(&mut h, START);
    until(&mut h, "a lane without a value", |h| h.query_by_label("no value yet").is_some());
    assert!(h.query_by_label_contains("0 readings").is_some());
}

#[test]
fn only_the_picked_chip_shows_its_timers() {
    let bench = Bench::new();
    let mut h = tile(&bench, MONITOR);
    h.state_mut().bus_mut().pick(Some(CHIP));
    until(&mut h, "the other chip", |h| h.query_by_label(STOPPED).is_none());
    h.state_mut().bus_mut().pick(Some(MONITOR));
    until(&mut h, "the monitor", |h| h.query_by_label(STOPPED).is_some());
}

#[test]
fn a_timer_is_forgotten_with_a_click() {
    let bench = Bench::new();
    let mut h = tile(&bench, MONITOR);
    click(&mut h, "Forget Cell 1 Voltage");
    until(&mut h, "an empty list", |h| h.query_by_label(STOPPED).is_none());
    assert_eq!(h.state().bus().file().expect("read").timers, []);
}

/// Needs `Chart::again` in the detail of the picked register.
#[test]
fn a_register_is_read_again_at_the_time_chosen() {
    let bench = Bench::new();
    let mut h = tile(&bench, MONITOR);
    click(&mut h, "Forget Cell 1 Voltage");
    turn_on(&mut h);
    click(&mut h, CELL);
    until(&mut h, "the size of an hour", |h| h.query_by_label_contains("per hour").is_some());
    click(&mut h, "100 ms");
    until(&mut h, "the timer in the project", |h| every(h) == [Millis::new(100)]);
    until(&mut h, "its values", |h| h.query_by_label("3.700 to 3.700 V").is_some());

    // the speed of the bus has an "Other" too, above
    let other = h.get_all_by_label("Other").last().expect("the one of the timer");
    other.scroll_to_me();
    h.run_steps(4);
    h.get_all_by_label("Other").last().expect("the one of the timer").click();
    type_time(&mut h, "5 ms");
    until(&mut h, "the shortest time", |h| {
        h.query_by_label("The time between two reads is 10 ms to 1 h").is_some()
    });
    type_time(&mut h, "50 ms");
    until(&mut h, "the time typed", |h| every(h) == [Millis::new(50)]);

    click(&mut h, "Off");
    until(&mut h, "the timer stopped", |h| h.query_by_label("Cell 1 Voltage, every 50 ms: stopped").is_some());
    assert!(!recorded(&bench).iter().any(|lane| lane.path.ends_with(CELL)));
}

/// The times between two reads that the project keeps.
fn every(h: &Harness<'_, BusTile>) -> Vec<Millis<u32>> {
    let file = h.state().bus().file();
    file.map(|file| file.timers.iter().map(|timer| timer.every).collect()).unwrap_or_default()
}

/// Types `text` as the time between two reads.
fn type_time(h: &mut Harness<'_, BusTile>, text: &str) {
    const FIELD: &str = "Time between two reads";
    click(h, FIELD);
    until(h, "the field with the keyboard", |h| h.get_by_label(FIELD).accesskit_node().is_focused());
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.step();
    h.get_by_label(FIELD).type_text(text);
    h.step();
    h.key_press(egui::Key::Enter);
}
