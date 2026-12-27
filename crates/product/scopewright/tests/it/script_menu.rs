//! The menu of a script on the timeline (SCR-13): when it runs, and what its flag says while a recording starts it.

use egui::PointerButton;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use futures_lite::future::block_on;
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_api::sw_capture_api::Capture as _;
use sw_fake_device::FakePortwright;
use sw_script_api::EntryRuns;
use sw_script_track_ui::{RUN_THEM, WHEN_MENU, WHILE_RECORDING};
use wire_weaver::CallContext;

use crate::agents::StillClock;
use crate::keep::until;
use crate::script_track::{NAME, app_with, asks, click, entries, press, put};
use crate::settled::TestSession;
use crate::ui::Settled;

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
