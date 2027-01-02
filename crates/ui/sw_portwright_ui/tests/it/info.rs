//! The Device panel: it shows what the dongle says of itself and keeps the name and the notes in it.

use egui::{Event, Key, OutputCommand, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use futures_lite::future::block_on;
use portwright_api::SbuFunction;
use std::sync::Arc;
use sw_actors::{Actors, Settings};
use sw_api::sw_api_types::RoleOwned;
use sw_commands::Commands;
use sw_devices::FakeHub;
use sw_mock_portwright::MockPortwright;
use sw_mock_portwright::mock::ResetCause;
use sw_panel_testkit::{Bench, Opened, ROLE, shows, snapshot_options, until};
use sw_session_host::{Clock as _, SystemClock, Threads};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

fn open(bench: &Bench) -> Harness<'static, Opened> {
    let mut h = bench.open("portwright-info", "device", vec2(420.0, 564.0));
    until(&mut h, "the board", |h| shows(h, "board: Portwright B153 rev B, assumed"));
    h
}

/// Waits until the tooltip of `label` holds `text`, then takes the pointer away.
fn until_told(h: &mut Harness<'_, Opened>, label: &str, text: &str) {
    h.get_by_label(label).hover();
    until(h, text, |h| shows(h, text));
    h.event(Event::PointerGone);
    until(h, "the tooltip to close", |h| !shows(h, text));
}

/// Types `text` into the field `label` and presses Enter.
fn enter(h: &mut Harness<'_, Opened>, label: &str, text: &str) {
    h.get_by_label(label).focus();
    h.run_steps(2);
    h.get_by_label(label).type_text(text);
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(2);
}

#[test]
fn it_shows_what_the_dongle_is() {
    let bench = Bench::start();
    let mut h = open(&bench);
    until(&mut h, "the last item", |h| shows(h, "in use: 0 of 0 words"));
    // what lights the contacts of the board comes after what is read once
    until_told(&mut h, "Plug", "USB data: Connected. SBU pins: Free.");
    until_told(&mut h, "Header", "H1 and H2: In use by");
    for line in [
        "variant: Main, 2-port hub",
        "runs: 0.2.0",
        "build: debug",
        "cause: power on",
        "boots: 1",
    ] {
        assert!(shows(&h, line), "{line}");
    }
    h.snapshot_options("info", &snapshot_options());
}

#[test]
fn the_board_says_who_holds_the_pins_of_the_plug() {
    let bench = Bench::start();
    bench.mock.with(|state| state.sbu_function = SbuFunction::Swd);
    let mut h = open(&bench);
    until_told(&mut h, "Plug", "SBU pins: In use by an SWD session.");
}

#[test]
fn the_board_stands_left_of_the_name_the_notes_and_the_serial_number() {
    let bench = Bench::start();
    let h = open(&bench);
    let board = h.get_by_label("Portwright").rect();
    for beside in ["name", "notes", "0049002A…37363436"] {
        let place = h.get_by_label(beside).rect();
        assert!(board.right() < place.left(), "{beside}");
        assert!(board.top() <= place.top() + 6.0 && place.top() < board.bottom(), "{beside}");
    }
}

/// The Device panel in a tile `width` points wide, with notes that take several lines.
fn wide(bench: &Bench, width: f32) -> Harness<'static, Opened> {
    bench
        .mock
        .with(|state| state.label_notes = "Bench 2, left shelf. Its header is wired to the board under test.".to_owned());
    let mut h = bench.open("portwright-info", "device", vec2(width, 640.0));
    until(&mut h, "the board", |h| shows(h, "board: Portwright B153 rev B, assumed"));
    h
}

#[test]
fn the_picture_and_the_fields_grow_with_the_tile() {
    let bench = Bench::start();
    let (narrow, broad) = (wide(&bench, 420.0), wide(&bench, 760.0));
    let width = |h: &Harness<'_, Opened>, label: &str| h.get_by_label(label).rect().width();
    for label in ["Portwright", "name", "notes"] {
        let (narrow, broad) = (width(&narrow, label), width(&broad, label));
        assert!(broad > 1.4 * narrow, "{label}: {narrow} and {broad}");
    }
    assert!(broad.get_by_label("notes").rect().right() <= 760.0, "nothing goes past the tile");
    assert!(shows(&narrow, "0049002A…37363436"), "too little room for all of it");
    assert!(shows(&broad, "0049002A3133510B37363436"), "all of it fits");
}

#[test]
fn notes_take_as_many_lines_as_they_need() {
    let bench = Bench::start();
    let h = wide(&bench, 420.0);
    let height = |label: &str| h.get_by_label(label).rect().height();
    assert!(height("notes") > 1.5 * height("name"), "{} and {}", height("notes"), height("name"));
}

#[test]
fn a_name_is_kept_in_the_dongle() {
    let bench = Bench::start();
    let mut h = open(&bench);
    enter(&mut h, "name", "bench 2");
    until(&mut h, "the name", |h| shows(h, "name: bench 2"));
    assert!(shows(&h, "Kept until the dongle loses its power."));
    assert_eq!(bench.mock.with(|state| state.label.clone()), "bench 2");
}

#[test]
fn the_tooltip_says_when_a_name_is_lost_with_the_power() {
    let bench = Bench::start();
    let mut h = open(&bench);
    h.get_by_label("name").hover();
    until(&mut h, "the tooltip", |h| shows(h, "Every computer shows it, until the dongle loses its power."));
}

#[test]
fn notes_are_kept_in_the_dongle() {
    let bench = Bench::start();
    let mut h = open(&bench);
    enter(&mut h, "notes", "port 3 is loose");
    until(&mut h, "the notes", |h| shows(h, "notes: port 3 is loose"));
    assert_eq!(bench.mock.with(|state| state.label_notes.clone()), "port 3 is loose");
}

#[test]
fn a_name_is_not_shown_before_the_dongle_has_it() {
    let bench = Bench::start();
    let mut h = open(&bench);
    bench.mock.stuck(true);
    enter(&mut h, "name", "bench 2");
    assert!(h.get_by_label("name").accesskit_node().is_disabled());
    assert!(!shows(&h, "name: bench 2"));
    bench.mock.stuck(false);
}

#[test]
fn a_name_that_is_too_long_is_refused_with_the_reason() {
    let bench = Bench::start();
    bench.mock.with(|state| state.label = "bench 2".to_owned());
    let mut h = open(&bench);
    enter(&mut h, "name", &"x".repeat(40));
    until(&mut h, "the reason", |h| shows(h, "Longer than this device keeps (32"));
    assert!(shows(&h, "name: bench 2"));
    assert_eq!(bench.mock.with(|state| state.label.clone()), "bench 2");
}

#[test]
fn a_crash_says_why_and_what_was_left_of_it() {
    let bench = Bench::start();
    bench.mock.with(|state| {
        state.last_reset_cause = ResetCause::Watchdog;
        state.last_reset_message = "usb task did not answer".to_owned();
        state.boot_count = 32;
    });
    let mut h = open(&bench);
    until(&mut h, "the cause", |h| shows(h, "cause: watchdog"));
    until(&mut h, "the starts", |h| shows(h, "boots: 32"));
    assert!(shows(&h, "usb task did not answer"));
    let cause = h.get_by_label("cause").accesskit_node().description();
    assert_eq!(cause.as_deref(), Some("The dongle did not restart on purpose."));
}

#[test]
fn a_click_copies_the_whole_serial_number() {
    let bench = Bench::start();
    let mut h = open(&bench);
    h.get_by_label("0049002A…37363436").click();
    h.step();
    let whole = OutputCommand::CopyText("0049002A3133510B37363436".to_owned());
    assert!(h.output().platform_output.commands.contains(&whole));
}

#[test]
fn it_keeps_the_last_values_of_a_dongle_that_left() {
    let bench = Bench::start();
    bench.mock.with(|state| state.last_reset_message = "usb task did not answer".to_owned());
    let mut h = open(&bench);
    until(&mut h, "the version", |h| shows(h, "runs: 0.2.0"));
    bench.unplug();
    until(&mut h, "the dongle to be gone", |h| shows(h, "Not connected."));
    assert!(shows(&h, "runs: 0.2.0"));
    assert!(h.get_by_label("usb task did not answer").accesskit_node().is_disabled(), "the crash is old too");
    assert!(h.get_by_label("name").accesskit_node().is_disabled());
    bench.plug();
    until(&mut h, "the dongle to be back", |h| !shows(h, "Not connected."));
}

/// A session whose hub in memory found the dongle and connected it under [ROLE]; the hub, and the key it lists it by.
fn on_a_hub() -> (Bench, Arc<FakeHub>, String) {
    let clock = Arc::new(SystemClock::new());
    let actors = Actors::new("tester", Settings::default(), clock.now()).expect("the person joins");
    let commands = Commands::new(Arc::new(actors), clock, Arc::new(Threads), [1; 16]);
    let bench = Bench { commands, mock: MockPortwright::start() };
    let hub = Arc::new(FakeHub::new());
    bench.commands.use_hub(hub.clone());
    let key = hub.plug("portwright", "A000", bench.mock.api());
    let (api, cx) = (bench.commands.caller(), CallContext::local());
    let role = RoleOwned(MaxLen::new(ROLE.to_owned()).expect("a short role"));
    block_on(async {
        let devices = api.hub().devices(&cx).await.expect("the hub lists its devices").into_inner();
        let device = devices.into_iter().find(|device| device.key.0.as_str() == key).expect("it is plugged in");
        api.hub().bind(&cx, role.clone(), device.key).await.expect("the role is free");
        api.hub().connect(&cx, role).await.expect("the hub has the device");
    });
    (bench, hub, key)
}

#[test]
fn it_shows_the_usb_path_and_follows_it() {
    let (bench, hub, key) = on_a_hub();
    let mut h = open(&bench);
    until(&mut h, "the port", |h| shows(h, "USB path: 3-1"));
    hub.move_to_port(&key, "usb 3-2.4");
    until(&mut h, "the other port", |h| shows(h, "USB path: 3-2.4"));
}

#[test]
fn without_a_device_list_the_usb_path_says_why_it_is_not_there() {
    let bench = Bench::start();
    let mut h = open(&bench);
    until_told(&mut h, "USB path", "The device list does not say where it is.");
}

/// The panel of a dongle that crashed and started 32 times.
fn crashed(bench: &Bench) -> Harness<'static, Opened> {
    bench.mock.with(|state| {
        state.last_reset_cause = ResetCause::Watchdog;
        state.last_reset_message = "usb task did not answer".to_owned();
        state.boot_count = 32;
    });
    let mut h = open(bench);
    until(&mut h, "the starts", |h| shows(h, "boots: 32"));
    // not by the pointer: values that still come in can move the button
    h.get_by_label("Clear").click_accesskit();
    until(&mut h, "the question", |h| shows(h, "Send this to portwright0?"));
    h
}

#[test]
fn clearing_the_crash_record_asks_first_and_names_the_boots() {
    let bench = Bench::start();
    let mut h = crashed(&bench);
    assert!(shows(&h, "Data on the device is lost."));
    assert!(shows(&h, "The count of boots goes back to 0 with the crash record."));
    assert_eq!(bench.mock.with(|state| state.boot_count), 32, "nothing is sent before the yes");
    h.get_by_label("Send it").click_accesskit();
    until(&mut h, "the cleared record", |h| shows(h, "boots: 0"));
    until(&mut h, "the word of it", |h| shows(h, "The crash record is cleared"));
    assert!(!shows(&h, "usb task did not answer"));
}

#[test]
fn a_no_keeps_the_crash_record() {
    let bench = Bench::start();
    let mut h = crashed(&bench);
    h.get_by_label("Cancel").click_accesskit();
    until(&mut h, "the no", |h| shows(h, "Not sent: cancelled in the panel."));
    assert!(shows(&h, "usb task did not answer"));
    assert_eq!(bench.mock.with(|state| state.boot_count), 32);
}
