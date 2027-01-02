//! A recording that did not go on though its device is back (TL-4): its row says when it stopped and why, and a button
//! tries it again.

use crate::{panel, power};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use futures_lite::future::block_on;
use std::sync::Arc;
use sw_api::sw_session_api::InputState;
use sw_fake_device::{FakePortwright, Refusing};
use sw_record_testkit::{Bench, POWER};
use sw_record_ui::RecordPanel;
use ww_si::Fixed;

/// The button that tries again.
const RECORD_ON: &str = "Record on";

fn shows(h: &Harness<'_, RecordPanel>, text: &str) -> bool {
    h.query_all_by_label_contains(text).next().is_some()
}

/// Runs frames until a label holds `text`; the tries of a recording take seconds of the session's clock.
fn until_shown(bench: &Bench, h: &mut Harness<'_, RecordPanel>, text: &str) {
    bench.until(text, |_| {
        h.step();
        shows(h, text)
    });
}

/// Where the power meter's input stands.
fn state(bench: &Bench) -> Option<InputState> {
    let inputs = block_on(bench.api.session().inputs().list(&bench.api.cx())).expect("listed");
    inputs.iter().find(|input| input.source == power()).map(|input| input.state)
}

/// The panel over a recording of the power meter that did not go on, and the device that refuses.
fn given_up(bench: &Bench) -> (Harness<'static, RecordPanel>, Arc<Refusing<FakePortwright>>) {
    let mut h = panel(bench);
    bench.record(vec![power()]);
    bench.power.plug().measure(Fixed::new(120));
    bench.until("it records", |bench| state(bench) == Some(InputState::Recording));
    bench.commands.unmount(POWER);
    until_shown(bench, &mut h, "Recording goes on by itself when it is back.");
    let refusing = Arc::new(Refusing::new(Arc::new(FakePortwright::new()), "the meter is off"));
    bench.commands.mount(POWER, refusing.clone()).expect("a role of its own");
    until_shown(bench, &mut h, "did not open in 5 tries");
    (h, refusing)
}

#[test]
fn a_recording_that_did_not_go_on_says_why_and_goes_on_by_a_click() {
    let bench = Bench::new();
    let (mut h, refusing) = given_up(&bench);
    assert!(shows(&h, "Stopped at ") && shows(&h, "the meter is off"), "when and why");
    assert!(!shows(&h, "Unplugged"), "its device is there");

    refusing.allow();
    h.get_by_label(RECORD_ON).click_accesskit();
    bench.until("it goes on", |bench| {
        h.step();
        state(bench) == Some(InputState::Recording) && !shows(&h, "did not open")
    });
    assert!(h.query_by_label(RECORD_ON).is_none(), "nothing is left to try");
}

#[test]
fn a_recording_that_did_not_go_on_ends_by_stop_waiting() {
    let bench = Bench::new();
    let (mut h, _refusing) = given_up(&bench);
    h.get_by_label("Stop waiting").click_accesskit();
    bench.until("nothing waits", |bench| {
        h.step();
        state(bench) != Some(InputState::Waiting) && h.query_by_label(RECORD_ON).is_none()
    });
}
