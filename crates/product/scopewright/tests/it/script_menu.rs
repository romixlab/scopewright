//! The menu of a script on the timeline (SCR-13): when it runs, and what its flag says while a recording starts it.

use egui::{Event, PointerButton, pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use futures_lite::future::block_on;
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_api::sw_capture_api::Capture as _;
use sw_fake_device::FakePortwright;
use sw_script_api::EntryRuns;
use sw_script_track_ui::{CHECK_MENU, PUT_MENU, RUN_THEM, WHEN_MENU, WHILE_RECORDING};
use wire_weaver::CallContext;

use crate::agents::StillClock;
use crate::analysis::bursts;
use crate::keep::{mounted, until};
use crate::script_track::{NAME, app_with, asks, click, entries, on_lane, press, put};
use crate::scripts_run::worker_beside;
use crate::settled::TestSession;
use crate::ui::{Settled, app_on};

/// A script that waits for something that never comes.
const WAITS: &str = "loop { sleep(q(\"1 h\")); }";

/// Opens the menu of the flag that says `word` of the script, and in it the choice when it runs.
fn open_when(h: &mut Harness<'static, Settled>, word: &str) {
    let flag = h.get_by_label(&format!("{NAME}, {word}")).rect().center();
    press(h, flag, PointerButton::Secondary);
    click(h, &format!("{WHEN_MENU} \u{23f5}"));
}

fn says(h: &mut Harness<'static, Settled>, word: &str) {
    let label = format!("{NAME}, {word}");
    until(h, &label, |h| h.query_by_label(&label).is_some());
}

#[test]
fn a_script_set_to_run_while_recording_asks_and_says_what_it_waits_for() {
    let session = TestSession::on_clock("roman", [1; 16], Arc::new(StillClock));
    let mut h = app_with(&session, WAITS);
    put(&mut h, &session);
    open_when(&mut h, "not started");
    let is_off = |label: &str| h.get_by_label(label).accesskit_node().is_disabled();
    assert!(is_off("As a check"), "only an entry on a track is a check");
    assert!(!is_off("In play"));
    click(&mut h, WHILE_RECORDING);
    until(&mut h, "the entry says so", |_| entries(&session).entries[0].when.runs == EntryRuns::WhileRecording);

    asks(&mut h);
    says(&mut h, "waits for your yes");
    click(&mut h, RUN_THEM);
    says(&mut h, "waits for a recording");
    assert!(h.query_by_label(RUN_THEM).is_none(), "the card is gone");

    recording(&session);
    says(&mut h, "waiting, fired 0 times");
    assert!(h.query_by_label(RUN_THEM).is_none(), "no card opens over a recording");
    block_on(session.served().capture().stop(&CallContext::local(), None)).expect("it records");
    says(&mut h, "waits for a recording");
}

/// The person records a receiver of a device.
fn recording(session: &TestSession) {
    crate::stop::recording(session, &Arc::new(FakePortwright::new()));
}

#[test]
fn a_script_whose_device_is_not_connected_is_offered_once_it_is() {
    let session = TestSession::on_clock("roman", [1; 16], Arc::new(StillClock));
    let mut h = app_with(&session, "devices.pw0.plug.vbus_cycle(q(\"500 ms\"));");
    let middle = on_lane(&h, 0.5);
    press(&mut h, middle, PointerButton::Secondary);
    click(&mut h, &format!("{PUT_MENU} \u{23f5}"));
    let is_off = |h: &Harness<'static, Settled>| h.query_by_label(NAME).map(|entry| entry.accesskit_node().is_disabled());
    until(&mut h, "it is off without its device", |h| is_off(h) == Some(true));
    h.get_by_label(NAME).hover();
    until(&mut h, "the tooltip says why", |h| h.query_by_label_contains("Connect it first").is_some());

    mounted(&session);
    until(&mut h, "it is on with its device", |h| is_off(h) == Some(false));
}

#[test]
fn a_lane_of_events_that_an_analysis_made_takes_no_check() {
    let dir = tempfile::tempdir().expect("a folder");
    let session = TestSession::on_clock("roman", [1; 16], Arc::new(StillClock));
    let found = bursts(&session, dir.path());
    assert!(!session.commands().is_on_tape(found.run), "an analysis has no tape");
    worker_beside();
    let mut h = app_on(session);
    let head = |h: &Harness<'static, Settled>| {
        let heads = h.query_all_by_label_contains("info on ");
        // the lane of a result is under that of its sound
        heads.map(|head| head.rect().center().y).reduce(f32::max)
    };
    until(&mut h, "both lanes are drawn", |h| h.query_all_by_label_contains("info on ").count() >= 2);
    let y = head(&h).expect("two lanes");
    let (from, to) = (pos2(500.0, y), pos2(700.0, y));
    for event in [
        Event::PointerMoved(from),
        button(from, true),
        Event::PointerMoved(to),
        button(to, false),
    ] {
        h.event(event);
        h.step();
    }
    press(&mut h, pos2(600.0, y), PointerButton::Secondary);
    click(&mut h, &format!("{CHECK_MENU} \u{23f5}"));
    let entry = h.get_by_label("Has so many edges");
    assert!(entry.accesskit_node().is_disabled());
    entry.hover();
    until(&mut h, "the tooltip says why", |h| {
        h.query_by_label_contains("A check reads a series of numbers").is_some()
    });
}

/// The primary button goes down or up at `pos`.
fn button(pos: egui::Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    }
}
