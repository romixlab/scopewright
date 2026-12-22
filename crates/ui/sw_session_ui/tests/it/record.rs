//! Record and Stop in the Sources tool: the sources ticked are what the recording writes.

use crate::{Bench, disabled, until};
use egui_kittest::kittest::Queryable as _;
use std::sync::atomic::Ordering;
use sw_api::Scopewright as _;
use sw_api::sw_capture_api::{Capture as _, CaptureState, RecordOntoOwned, RecordSpecOwned};
use sw_session_ui::{RECORD, STOP};
use wire_weaver::CallContext;

/// 75 s of session time.
const LATER_NS: i64 = 75_000_000_000;

#[test]
fn the_sources_ticked_record_until_stop() {
    let bench = Bench::new();
    let mut h = bench.harness();
    assert!(disabled(&h, RECORD), "nothing is picked yet");
    h.get_by_label("plug.current").click();
    h.get_by_label("console[0].received").click();
    h.run_steps(2);
    assert!(!disabled(&h, RECORD), "two sources are picked");
    h.get_by_label("2 picked");
    h.snapshot_options("picked", &sw_ui_testkit::snapshot_options());

    h.get_by_label(RECORD).click();
    until(&mut h, "Stop", |h| h.query_by_label(STOP).is_some());
    let paths: Vec<String> = bench.recorded().iter().map(|source| source.path.as_str().to_owned()).collect();
    assert_eq!(paths, ["plug.current", "console[0].received"], "a track for each source ticked, none other");
    assert!(!disabled(&h, "plug.current"), "a source recorded can be stopped alone");
    assert_eq!(h.query_all_by_label("rec").count(), 2, "the sources recorded are marked");
    bench.clock.nanos.store(LATER_NS, Ordering::SeqCst);
    until(&mut h, "the recording's length", |h| h.query_by_label("1:15").is_some());
    h.snapshot_options("recording", &sw_ui_testkit::snapshot_options());

    h.get_by_label(STOP).click();
    until(&mut h, "Record", |h| h.query_by_label(RECORD).is_some());
    assert_eq!(bench.state(), CaptureState::Idle, "the recording stopped");
    assert!(!disabled(&h, RECORD), "the picks stay for the next recording");
    h.get_by_label("2 picked");
}

#[test]
fn the_device_ticks_every_source_that_records() {
    let bench = Bench::new();
    let mut h = bench.harness();
    let open = bench.sources().iter().filter(|source| source.blocked.is_none()).count();
    h.get_by_label("pw0").click();
    h.run_steps(2);
    h.get_by_label(format!("{open} picked").as_str());
    h.get_by_label("pw0").click();
    h.run_steps(2);
    h.get_by_label("0 picked");
}

#[test]
fn a_source_that_cannot_record_is_disabled() {
    let bench = Bench::new();
    let h = bench.harness();
    let blocked: Vec<_> = bench.sources().into_iter().filter(|source| source.blocked.is_some()).collect();
    assert!(!blocked.is_empty(), "the fake Portwright has a stream a recording cannot open");
    for source in blocked {
        assert!(disabled(&h, source.source.path.as_str()), "{} cannot be ticked", source.name.as_str());
    }
}

/// An agent's recording shows in the tab, with the sources it writes, and the person stops it there.
#[test]
fn a_recording_started_over_the_api_shows_and_stops_here() {
    let bench = Bench::new();
    let mut h = bench.harness();
    let every = RecordSpecOwned { sources: None, onto: RecordOntoOwned::Gathering };
    futures_lite::future::block_on(bench.served.capture().record(&CallContext::local(), every)).expect("a tape records");
    until(&mut h, "Stop", |h| h.query_by_label(STOP).is_some());
    assert_eq!(h.query_all_by_label("rec").count(), bench.recorded().len(), "each source recorded is marked");
    h.get_by_label(STOP).click();
    until(&mut h, "Record", |h| h.query_by_label(RECORD).is_some());
    assert_eq!(bench.state(), CaptureState::Idle);
}

/// Picks last through a recording: once one started elsewhere stops, Record takes what it recorded, not greyed out
/// with nothing picked (TL-275).
#[test]
fn what_recorded_is_picked_once_the_recording_stopped() {
    let bench = Bench::new();
    let mut h = bench.harness();
    let every = RecordSpecOwned { sources: None, onto: RecordOntoOwned::Gathering };
    futures_lite::future::block_on(bench.served.capture().record(&CallContext::local(), every)).expect("a tape records");
    until(&mut h, "Stop", |h| h.query_by_label(STOP).is_some());
    let recorded = bench.recorded().len();
    futures_lite::future::block_on(bench.served.capture().stop(&CallContext::local(), None)).expect("it stops");
    until(&mut h, "Record", |h| h.query_by_label(RECORD).is_some());
    h.get_by_label(format!("{recorded} picked").as_str());
    assert!(!disabled(&h, RECORD), "the same sources record again");
}

/// While a recording runs, a tick starts its source and an untick stops it, the others going on (TL-275).
#[test]
fn a_tick_starts_or_stops_its_source_while_others_record() {
    let bench = Bench::new();
    let mut h = bench.harness();
    h.get_by_label("plug.current").click();
    h.run_steps(2);
    h.get_by_label(RECORD).click();
    until(&mut h, "Stop", |h| h.query_by_label(STOP).is_some());
    assert!(!disabled(&h, "console[0].received"), "a source not recorded can start while another records");

    h.get_by_label("console[0].received").click();
    until(&mut h, "two sources recorded", |h| h.query_all_by_label("rec").count() == 2);
    let paths = |bench: &Bench| bench.recorded().iter().map(|source| source.path.as_str().to_owned()).collect::<Vec<_>>();
    assert_eq!(paths(&bench), ["plug.current", "console[0].received"], "it joined the recording");

    h.get_by_label("plug.current").click();
    until(&mut h, "one source recorded", |h| h.query_all_by_label("rec").count() == 1);
    assert_eq!(paths(&bench), ["console[0].received"], "the other source records on");
    assert!(matches!(bench.state(), CaptureState::Recording { .. }), "the recording goes on");

    h.get_by_label("console[0].received").click();
    until(&mut h, "Record", |h| h.query_by_label(RECORD).is_some());
    assert_eq!(bench.state(), CaptureState::Idle, "the recording ended with its last source");
}
