//! The GPIO panel on the mock dongle: it shows its pins and sets them as clicked.

use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use std::sync::Arc;
use sw_api::sw_api_types::SessionTime;
use sw_live::LiveItem;
use sw_mock_portwright::MockPortwright;
use sw_panel_testkit::{Bench, HeldClock, Opened, ROLE, shows, snapshot_options, until};
use sw_session_host::{Clock, SystemClock};
use ww_si::{Millis, Nanos};

/// The mock's header in a panel, read: its pins are `H0` to `H3`, all off but the UART's `H1` and `H2`.
fn open(bench: &Bench) -> Harness<'static, Opened> {
    let mut h = bench.open("gpio-bank", "gpio[1]", vec2(420.0, 580.0));
    until(&mut h, "the last pin", |h| shows(h, "H3 mode: Off") && shows(h, "portwright0: live"));
    h
}

/// Clicks the item `label` of the header's first pin: its controls are the first ones of the window.
fn click(h: &Harness<'_, Opened>, label: &str) {
    h.get_all_by_label(label).next().expect("the first pin has the item").click();
}

/// A bench whose signals are at 3.3 V.
fn powered() -> Bench {
    powered_on(Arc::new(SystemClock::new()))
}

/// As [powered], in a session on `clock`.
fn powered_on(clock: Arc<dyn Clock>) -> Bench {
    let mock = MockPortwright::start();
    mock.with(|state| state.vio_mv = 3_300);
    Bench::on_clock(mock, clock)
}

/// How often the pins of the picture are read, and the time between two readings: their lanes show a line, not one point.
const READINGS: u32 = 4;
const BETWEEN: Millis<u32> = Millis::new(1_000);

/// When the level of `pin` of the header was read last.
fn read_at(bench: &Bench, pin: u32) -> Option<SessionTime> {
    let live = bench.commands.live().expect("a store in memory");
    let track = live.track(&LiveItem { role: ROLE.to_owned(), name: format!("gpio[1].pin[{pin}].level") })?;
    let captures = live.captures();
    let known = captures.store().covered(track.run?, captures.clock().key())?;
    Some(SessionTime::new(Nanos::new(known.0)))
}

#[test]
fn it_shows_the_pins_of_the_bank() {
    let clock = Arc::new(HeldClock::at(Nanos::new(0)));
    let bench = powered_on(clock.clone());
    let mut h = open(&bench);
    assert!(shows(&h, "Header"));
    assert!(shows(&h, "signal level: 3.300 V"));
    assert!(shows(&h, "H0 level –"), "a pin that is off has no level");
    until(&mut h, "the level of a pin the UART holds", |h| shows(h, "H1 level 1"));
    until(&mut h, "the rest of the picture", |h| shows(h, "H2 level 0") && shows(h, "H3 speed: Slow"));
    for _reading in 0..READINGS {
        clock.advance(BETWEEN);
        until(&mut h, "the next reading", |_| {
            [1, 2].iter().all(|pin| read_at(&bench, *pin) == Some(bench.commands.now()))
        });
    }
    h.run_steps(2);
    h.snapshot_options("gpio", &snapshot_options());
}

#[test]
fn a_click_sets_mode_and_level() {
    let bench = powered();
    let mut h = open(&bench);
    assert!(shows(&h, "H0 drive: –"));
    click(&h, "Out");
    until(&mut h, "an output", |h| shows(h, "H0 is an output.") && shows(h, "H0 mode: Out"));
    until(&mut h, "its first level", |h| shows(h, "H0 drive: 0"));
    click(&h, "1");
    until(&mut h, "a high", |h| shows(h, "H0 drive: 1") && shows(h, "H0 level 1"));
}

#[test]
fn a_click_sets_the_pull_of_an_input() {
    let bench = powered();
    let mut h = open(&bench);
    assert!(shows(&h, "H0 pull: –"), "a pin that is off uses no pull");
    click(&h, "In");
    until(&mut h, "an input", |h| shows(h, "H0 mode: In") && shows(h, "H0 pull: none"));
    click(&h, "up");
    until(&mut h, "a pull-up", |h| shows(h, "H0 pull: up") && shows(h, "H0 level 1"));
    // a reading of the pin can come before the answer
    until(&mut h, "the answer", |h| shows(h, "H0 is pulled up."));
}

#[test]
fn a_pin_another_function_holds_keeps_its_row_without_controls() {
    let bench = powered();
    let h = open(&bench);
    assert!(shows(&h, "held by another function"));
    let has_mode = ["H0 mode", "H1 mode", "H2 mode", "H3 mode"].map(|mode| shows(&h, mode));
    assert_eq!(has_mode, [true, false, false, true], "H1 and H2 are the UART's: no mode to click");
    assert!(shows(&h, "H1 drive: –"));
}

#[test]
fn a_refusal_shows_the_dongles_reason() {
    // no signal voltage: the plug's lines cannot be driven
    let bench = Bench::start();
    let mut h = bench.open("gpio-bank", "gpio[0]", vec2(420.0, 400.0));
    until(&mut h, "the pins", |h| shows(h, "SBU2 mode: Off") && shows(h, "portwright0: live"));
    click(&h, "Out");
    until(&mut h, "the reason", |h| shows(h, "No power on"));
    assert!(shows(&h, "SBU1 mode: Off"), "nothing shows as done");
}

#[test]
fn it_keeps_the_last_values_of_a_dongle_that_left() {
    let bench = powered();
    let mut h = open(&bench);
    bench.unplug();
    until(&mut h, "the dongle to be gone", |h| shows(h, "Not connected."));
    assert!(shows(&h, "H3 mode: Off"));
    bench.plug();
    until(&mut h, "the dongle to be back", |h| !shows(h, "Not connected."));
}

/// Whether the control `label` takes a click now.
fn takes_input(h: &Harness<'_, Opened>, label: &str) -> bool {
    !h.get_by_label(label).accesskit_node().is_disabled()
}

/// The time after which the mark comes is tested in `sw_device_panels`.
#[test]
fn a_dongle_that_does_not_answer_shows_that_it_was_asked() {
    let bench = powered();
    let mut h = open(&bench);
    bench.mock.stuck(true);
    click(&h, "Medium");
    h.step();
    assert!(takes_input(&h, "H0 speed"), "not at once");
    until(&mut h, "the mark of a request on its way", |h| !takes_input(h, "H0 speed"));
}

/// How many levels and how many gaps the live values have of the header's pin `pin`; `None` while it has no track.
fn kept(bench: &Bench, pin: u32) -> Option<(usize, usize)> {
    let live = bench.commands.live().expect("the session keeps live values");
    let item = LiveItem { role: ROLE.to_owned(), name: format!("gpio[1].pin[{pin}].level") };
    let lane = live.track(&item)?;
    let (run, store) = (lane.run.expect("the lane names its run"), live.captures().store());
    let snapshot = store.snapshot().expect("the store reads");
    let track = snapshot.runs.get(&run)?.tracks.get(&lane.track)?;
    let read = track.items(None, store.cache()).expect("the track reads");
    Some((read.items.len(), store.gaps(run, lane.track).len()))
}

/// What the lane `label` says to accessibility.
fn said(h: &Harness<'_, Opened>, label: &str) -> String {
    h.get_by_label(label).accesskit_node().value().unwrap_or_default()
}

/// The times are tested in `levels`, with a clock the test sets.
#[test]
fn a_level_is_kept_while_it_is_read_and_its_lane_says_it_in_words() {
    let bench = powered();
    let mut h = open(&bench);
    until(&mut h, "the high of H1", |h| said(h, "H1 level over time").contains("high"));
    until(&mut h, "the low of H2", |h| said(h, "H2 level over time").contains("low"));
    assert_eq!(kept(&bench, 1).map(|(levels, _)| levels), Some(1), "a level that stays is one");
    assert_eq!(kept(&bench, 3), None, "a pin that is off has no level to keep");
}

#[test]
fn a_pin_switched_off_and_on_again_has_a_gap() {
    let bench = powered();
    let mut h = open(&bench);
    click(&h, "In");
    until(&mut h, "its first level", |_| kept(&bench, 0).is_some_and(|(levels, _)| levels > 0));
    // a control takes no click before the last one is answered
    until(&mut h, "the answer", |h| shows(h, "H0 is an input."));
    click(&h, "Off");
    until(&mut h, "the pin to be off", |h| shows(h, "H0 mode: Off") && shows(h, "H0 level –"));
    until(&mut h, "the answer", |h| shows(h, "H0 is off."));
    click(&h, "In");
    // the store lists a gap once a level ended it, the same one as before too
    until(&mut h, "a level after the gap", |_| kept(&bench, 0).is_some_and(|(_, gaps)| gaps > 0));
}

/// The least a lane needs for its line and the names of its levels.
const LANE_LEAST: f32 = 56.0;
/// The room between the content of a panel and its edge.
const EDGE: f32 = 12.0;
/// The least width of a panel whose controls are whole.
const WHOLE: f32 = 390.0;

#[test]
fn every_lane_lies_inside_the_panel_whatever_its_width() {
    let bench = powered();
    for width in [300.0, WHOLE, 420.0, 440.0, 450.0, 480.0, 700.0] {
        let mut h = bench.open("gpio-bank", "gpio[1]", vec2(width, 640.0));
        until(&mut h, "the last pin", |h| shows(h, "H3 level over time"));
        // the first frame has no fonts yet
        h.step();
        let edge = if width < WHOLE { 0.0 } else { EDGE };
        for pin in ["H0", "H1", "H2", "H3"] {
            let lane = h.get_by_label(&format!("{pin} level over time")).rect();
            // the level stands before its lane
            let level = h.get_all_by_label_contains(&format!("{pin} level ")).next().expect("the level now").rect();
            assert!(lane.left() >= edge && lane.right() <= width - edge, "{pin} at {width} points: {lane:?}");
            assert!(lane.width() >= LANE_LEAST, "{pin} at {width} points has no room for its line: {lane:?}");
            assert!(!lane.intersects(level), "{pin} at {width} points lies over its level");
        }
    }
}

#[test]
fn a_pin_out_of_view_is_not_drawn_and_its_level_is_kept() {
    let bench = powered();
    let mut h = bench.open("gpio-bank", "gpio[1]", vec2(420.0, 110.0));
    until(&mut h, "the first pin", |h| shows(h, "H0 mode: Off"));
    until(&mut h, "the level of a pin the UART holds", |_| kept(&bench, 2).is_some());
    assert!(!shows(&h, "H3 mode"), "the last pin is far below the window");
}
