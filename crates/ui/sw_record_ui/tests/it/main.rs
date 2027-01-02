//! The Record panel, headless through `egui_kittest`, over the real command API behind its gate and the fake session of
//! `sw_record_testkit`.
//!
//! A test clicks with `click_accesskit`: a pointer's click takes three frames, and a row may grow between them as its
//! level arrives, so the click would miss.
//!
//! After an intended visual change: `just snapshots`, then commit the PNG files under `tests/snapshots/`.

mod asked;
mod delays;
mod lanes;
mod list;
mod meter;
mod missing;
mod refused;
mod setup;
mod states;
mod strays;
mod stuck;
mod wide;

use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use sw_api::sw_capture_api::CaptureState;
use sw_record_testkit::Bench;
use sw_record_ui::{RECORD, RecordPanel, STOP};
use ve_basics::calls::im_promise::{Runtime, Settings, Wake};

/// The panel's size in the tests that click: every input in view.
const TALL: egui::Vec2 = vec2(360.0, 6000.0);

/// Most frames a test waits for an answer; each frame ends once the session's work it started ended.
const STEPS_MAX: usize = 1_000;

/// The panel on `bench`, its first read answered.
fn panel(bench: &Bench) -> Harness<'static, RecordPanel> {
    let (runtime, manual) = Runtime::manual(Wake::None, Settings::default());
    let api = bench.api.clone().promises(runtime);
    let panel = RecordPanel::new(api, Vec::new());
    let mut h = sw_ui_testkit::settled_with(TALL, (manual, bench.tasks.clone()), RecordPanel::ui, panel);
    // the first frames were laid out without the theme: a click would miss
    h.run_steps(2);
    until(&mut h, "the inputs are read", |h| h.query_by_label(RECORD).is_some());
    h
}

/// Runs frames until `done` holds.
fn until(h: &mut Harness<'_, RecordPanel>, what: &str, done: impl Fn(&Harness<'_, RecordPanel>) -> bool) {
    for _ in 0..STEPS_MAX {
        if done(h) {
            return;
        }
        h.step();
    }
    panic!("{what}: not within {STEPS_MAX} frames; the panel shows {:#?}", h.root());
}

#[test]
fn a_ticked_input_records_and_stop_ends_it() {
    let bench = Bench::new();
    let mut h = panel(&bench);
    let input = bench.sources().into_iter().find(|source| source.source == power()).expect("listed");
    assert_eq!(bench.state(), CaptureState::Idle);

    h.query_all_by_label(input.name.as_str())
        .next()
        .expect("the power meter has a row")
        .click_accesskit();
    // the buttons stand above the list, so they know of the tick a frame later
    until(&mut h, "Record is on", |h| !h.get_by_label(RECORD).accesskit_node().is_disabled());
    h.get_by_label(RECORD).click_accesskit();
    until(&mut h, "it records", |_| matches!(bench.state(), CaptureState::Recording { .. }));

    // the button waits for the answer of Record
    until(&mut h, "Stop is on", |h| !h.get_by_label(STOP).accesskit_node().is_disabled());
    h.get_by_label(STOP).click_accesskit();
    until(&mut h, "it stopped", |_| bench.state() == CaptureState::Idle);
}

/// The power meter's input.
fn power() -> sw_api::sw_api_types::SourceRefOwned {
    sw_record_testkit::source(sw_record_testkit::POWER, "plug.current")
}

/// The control that listens to the card of `bench`, as a screen reader names it.
fn preview_of(bench: &Bench) -> String {
    let card = sw_record_testkit::source(sw_record_testkit::SOUND, "samples");
    let listed = bench.sources().into_iter().find(|listed| listed.source == card).expect("the card is listed");
    format!("Preview {}", listed.name.as_str())
}
