//! The time after which the plug goes off by itself, on the mock dongle: it counts down on the window's clock, which a
//! test moves by its frames, while the dongle's own clock stands still until `advance`.
//!
//! How many frames an answer takes is up to the machine, so no test expects a time right after one: [passes] moves the
//! dongle's clock past the window's, and the countdown follows it.

use egui::{Rect, Theme, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use portwright_api::{Ampere, MeterReading, VbusMode, VbusState, Volt};
use sw_panel_testkit::{Bench, Opened, shows, snapshot_options, until};
use ww_si::Millis;

/// The plug is on, with a limit that no click here asks for.
fn mode() -> VbusMode {
    VbusMode::ForceOn { max_voltage: Volt::milli(5_600) }
}

/// A session with a dongle whose plug is on.
fn bench() -> Bench {
    let bench = Bench::start();
    bench.mock.with(|state| {
        state.plug_vbus = VbusState::On;
        state.plug_vbus_mode = mode();
        state.reading = MeterReading { vbus_in: Volt::milli(5_040), current: Ampere::milli(120) };
    });
    bench.mock.advance(Millis::new(100));
    bench
}

/// The Power panel, once it says that the plug stays on.
fn open(bench: &Bench) -> Harness<'static, Opened> {
    let mut h = panel(bench);
    until(&mut h, "no time", |h| shows(h, "Plug VBUS: on") && shows(h, "Auto-off: never"));
    h
}

fn panel(bench: &Bench) -> Harness<'static, Opened> {
    bench.open("portwright-power", "plug", vec2(420.0, 680.0))
}

/// Picks `time` in the menu and waits for `answer` in the panel's foot. The dongle tells its observers after it.
fn pick(bench: &Bench, h: &mut Harness<'_, Opened>, (time, answer): (&str, &str)) {
    h.get_by_label("Set time").click();
    until(h, "the menu", |h| h.query_by_label(time).is_some());
    // its first frame only measures it, and it may stand elsewhere in the next
    h.run_steps(2);
    h.get_by_label(time).click();
    until(h, "the answer", |h| shows(h, answer));
    bench.mock.advance(Millis::new(100));
}

/// The plug goes off five minutes from now.
fn five_minutes(bench: &Bench, h: &mut Harness<'_, Opened>) {
    pick(bench, h, ("5 min", "Plug VBUS goes off 5:00 from now."));
    until(h, "the countdown", |h| shows(h, "Auto-off: in "));
}

/// `time` passes on the dongle, more than on the window so far; then the panel shows `left`.
fn passes(bench: &Bench, h: &mut Harness<'_, Opened>, (time, left): (Millis<u32>, &str)) {
    bench.mock.advance(time);
    until(h, left, |h| shows(h, &format!("Auto-off: in {left}")));
}

const TWO_MINUTES: Millis<u32> = Millis::new(120_000);

/// The time left on the dongle itself.
fn left(bench: &Bench) -> Option<Millis<u32>> {
    bench.mock.look(|state| state.off_after.left(state.up_us))
}

fn plug(bench: &Bench) -> (VbusState, VbusMode) {
    bench.mock.look(|state| (state.plug_vbus, state.plug_vbus_mode.clone()))
}

fn is_off(h: &Harness<'_, Opened>, name: &str) -> bool {
    h.get_by_label(name).accesskit_node().is_disabled()
}

#[test]
fn it_counts_down_while_the_dongle_says_nothing() {
    let bench = bench();
    let mut h = open(&bench);
    five_minutes(&bench, &mut h);
    passes(&bench, &mut h, (TWO_MINUTES, "3:00"));
    let on_the_dongle = left(&bench);
    for time in ["2:59", "2:58", "2:50"] {
        until(&mut h, time, |h| shows(h, &format!("Auto-off: in {time}")));
    }
    assert_eq!(left(&bench), on_the_dongle, "the dongle's clock stood still, the window's did not");
    assert_eq!(plug(&bench), (VbusState::On, mode()), "the menu writes the time alone");
}

#[test]
fn renew_sets_the_same_time_again() {
    let bench = bench();
    let mut h = open(&bench);
    five_minutes(&bench, &mut h);
    passes(&bench, &mut h, (TWO_MINUTES, "3:00"));
    h.get_by_label("Renew").click();
    until(&mut h, "the dongle to count anew", |_| left(&bench) > Some(Millis::new(299_000)));
    passes(&bench, &mut h, (Millis::new(60_000), "4:00"));
    assert!(left(&bench) > Some(Millis::new(239_000)), "one of five minutes passed since");
    assert_eq!(plug(&bench), (VbusState::On, mode()), "neither the switch nor its limit was written");
}

#[test]
fn never_ends_the_time() {
    let bench = bench();
    let mut h = open(&bench);
    assert!(is_off(&h, "Renew"), "there is no time to set again");
    five_minutes(&bench, &mut h);
    assert!(!is_off(&h, "Renew"));
    pick(&bench, &mut h, ("never", "Plug VBUS stays on until it is switched off."));
    until(&mut h, "no time", |h| shows(h, "Auto-off: never"));
    assert_eq!(left(&bench), None);
    assert_eq!(plug(&bench), (VbusState::On, mode()));
    assert!(is_off(&h, "Renew"));
}

#[test]
fn at_the_end_it_says_why_the_plug_is_off() {
    let bench = bench();
    let mut h = open(&bench);
    pick(&bench, &mut h, ("1 min", "Plug VBUS goes off 1:00 from now."));
    until(&mut h, "the countdown", |h| shows(h, "Auto-off: in "));
    bench.mock.advance(Millis::new(60_000));
    until(&mut h, "the end", |h| shows(h, "Auto-off: time ran out") && shows(h, "Plug VBUS: off"));
    assert_eq!(plug(&bench), (VbusState::TimeUp, VbusMode::ForceOff));
    assert!(is_off(&h, "Renew") && is_off(&h, "Set time"), "a plug that is off has no time to stay on");

    h.get_by_label("Plug VBUS").click();
    until(&mut h, "the answer", |h| shows(h, "Plug VBUS is switched on"));
    bench.mock.advance(Millis::new(100));
    until(&mut h, "the plug to be on, with no time", |h| {
        shows(h, "Plug VBUS: on") && shows(h, "Auto-off: never")
    });
}

#[test]
fn a_panel_opened_later_shows_the_time_that_is_left() {
    let bench = bench();
    let mut first = open(&bench);
    five_minutes(&bench, &mut first);
    passes(&bench, &mut first, (TWO_MINUTES, "3:00"));
    // the session may give it the value as it was said two minutes ago
    let mut second = panel(&bench);
    until(&mut second, "the countdown", |h| shows(h, "Auto-off: in "));
    passes(&bench, &mut second, (TWO_MINUTES, "1:00"));
}

#[test]
fn another_client_sets_the_time_too() {
    let bench = bench();
    let mut h = open(&bench);
    bench.mock.with(|state| {
        let now = state.up_us;
        state.off_after.set(Some(Millis::new(180_000)), now).expect("a time in the range");
    });
    bench.mock.advance(Millis::new(100));
    until(&mut h, "the countdown", |h| shows(h, "Auto-off: in "));
    passes(&bench, &mut h, (TWO_MINUTES, "1:00"));
}

#[test]
fn a_longer_time_moves_no_button() {
    let bench = bench();
    let mut h = open(&bench);
    let places = |h: &Harness<'_, Opened>| -> [Rect; 2] { ["Renew", "Set time"].map(|name| h.get_by_label(name).rect()) };
    let at_first = places(&h);
    assert!(at_first[1].right() <= 420.0, "the row fits its tile");
    five_minutes(&bench, &mut h);
    assert_eq!(places(&h), at_first);
    pick(&bench, &mut h, ("24 h", "Plug VBUS goes off 24:00:00 from now."));
    until(&mut h, "a day", |h| shows(h, "Auto-off: in 24:00:00") || shows(h, "Auto-off: in 23:5"));
    assert_eq!(places(&h), at_first);
}

fn snapshot(theme: Theme, name: &str) {
    let bench = bench();
    let mut h = panel(&bench);
    h.ctx.set_theme(theme);
    until(&mut h, "no time", |h| shows(h, "Plug VBUS: on") && shows(h, "Auto-off: never"));
    five_minutes(&bench, &mut h);
    h.remove_cursor();
    passes(&bench, &mut h, (TWO_MINUTES, "3:00"));
    until(&mut h, "the time of the picture", |h| shows(h, "Auto-off: in 2:32"));
    h.snapshot_options(name, &snapshot_options());
}

#[test]
fn it_looks_right_in_the_dark() {
    snapshot(Theme::Dark, "power_auto_off-dark");
}

#[test]
fn it_looks_right_in_the_light() {
    snapshot(Theme::Light, "power_auto_off-light");
}
