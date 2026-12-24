//! The Record panel, headless through `egui_kittest`, over the real command API behind its gate and the fake session of
//! `sw_record_testkit`.
//!
//! After an intended visual change: `just snapshots`, then commit the PNG files under `tests/snapshots/`.

use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use std::sync::Arc;
use sw_api::sw_api_types::SessionTime;
use sw_api::sw_capture_api::CaptureState;
use sw_record_testkit::Bench;
use sw_record_ui::{RECORD, RecordPanel, STOP};
use ve_basics::calls::im_promise::{Runtime, Settings, Wake};
use ww_si::Nanos;

/// The panel's size in the tests that click: every input in view.
const TALL: egui::Vec2 = vec2(360.0, 2000.0);

/// Most frames a test waits for an answer; each frame ends once the session's work it started ended.
const STEPS_MAX: usize = 1_000;

/// The panel on `bench`, its first read answered. Its clock stands still, so a drawn length is the same in every run.
fn panel(bench: &Bench) -> Harness<'static, RecordPanel> {
    let (runtime, manual) = Runtime::manual(Wake::None, Settings::default());
    let api = bench.api.clone().promises(runtime);
    let panel = RecordPanel::new(api, Arc::new(|| SessionTime::new(Nanos::new(0))), Vec::new());
    let mut h = sw_ui_testkit::settled_with(TALL, (manual, bench.tasks.clone()), RecordPanel::ui, panel);
    ve_theme::setup(&h.ctx);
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

    h.query_all_by_label(input.name.as_str()).next().expect("the power meter has a row").click();
    h.step();
    h.get_by_label(RECORD).click();
    until(&mut h, "it records", |h| h.query_by_label(STOP).is_some());
    assert!(matches!(bench.state(), CaptureState::Recording { .. }));

    h.get_by_label(STOP).click();
    until(&mut h, "it stopped", |h| h.query_by_label(RECORD).is_some());
    assert_eq!(bench.state(), CaptureState::Idle);
}

/// The power meter's input.
fn power() -> sw_api::sw_api_types::SourceRefOwned {
    sw_record_testkit::source(sw_record_testkit::POWER, "plug.current")
}
