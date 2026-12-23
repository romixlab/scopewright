//! A lane marks the time its stream did not record (TL-276): between two recordings, and after it stopped while
//! another source records on, so a stretch without data reads apart from one where nothing recorded.

use crate::record::Bench;
use crate::{State, harness, settle};
use egui::{ViewportId, vec2};
use egui_kittest::Harness;
use std::sync::atomic::Ordering;
use std::time::Duration;
use sw_api::Scopewright as _;
use sw_api_types::{RoleOwned, RunId, SourceRefOwned, TrackId};
use sw_capture::TickSpan;
use sw_capture_api::Capture as _;
use sw_fake_device::PortState;
use sw_timeline_ui::{Puck, give_puck};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_si::Fixed;

const S: i64 = 1_000_000_000;

/// Stops what `bench` records at `at_ns` of session time.
pub(crate) fn stop_at(bench: &Bench, at_ns: i64) {
    stop_some_at(bench, None, at_ns);
}

/// Stops the stream of pw0 at `path`, or all that `bench` records with `None`, at `at_ns` of session time.
fn stop_some_at(bench: &Bench, path: Option<&str>, at_ns: i64) {
    let source = |path: &str| SourceRefOwned {
        role: RoleOwned(MaxLen::new("pw0".to_owned()).expect("short")),
        path: MaxLen::new(path.to_owned()).expect("short"),
    };
    let sources = path.map(|path| MaxLen::new(vec![source(path)]).expect("one source"));
    bench.clock.now_ns.store(at_ns, Ordering::SeqCst);
    let served = bench.commands.clone().served();
    bench
        .run(async { served.capture().stop(&CallContext::local(), sources).await })
        .expect("a recording runs");
}

/// The first track of `run` that holds an item.
fn with_items(bench: &Bench, run: RunId) -> TrackId {
    let captures = bench.commands.captures();
    let store = captures.store();
    let snapshot = store.snapshot().expect("the store is readable");
    let tracks = &snapshot.runs.get(&run).expect("the run is written").tracks;
    let holds = |track: &TrackId| {
        let read = tracks[track].items(None, store.cache()).expect("the track reads");
        !read.items.is_empty()
    };
    tracks.keys().copied().find(holds).expect("an item was sent")
}

/// Asserts that `got` starts within 10 ms after `from_ns` and ends at `to_ns`.
fn after_to(got: TickSpan, (from_ns, to_ns): (i64, i64)) {
    assert!(
        (from_ns..=from_ns + S / 100).contains(&got.start().0),
        "starts where the recording stopped: {got:?}"
    );
    assert_eq!(got.end().0, to_ns, "ends where the next recording starts or at the session's time: {got:?}");
}

/// The panel draws while a stream records from 0 to 2 s and again from 4 s to 5 s; at 7 s, with nothing recording
/// since, its lane marks 2 s to 4 s alone as not recording.
#[test]
fn a_lane_marks_the_time_between_recordings_and_nothing_once_all_stopped() {
    let bench = Bench::new();
    let mut h = harness(bench.commands.clone());
    let first = bench.record(&["plug.current"]);
    bench.send(first, S, |pw0| pw0.plug().measure(Fixed::new(250)));
    settle(&mut h);
    stop_at(&bench, 2 * S);
    settle(&mut h);
    bench.clock.now_ns.store(4 * S, Ordering::SeqCst);
    let second = bench.record(&["plug.current"]);
    bench.send(second, 4 * S + S / 2, |pw0| pw0.plug().measure(Fixed::new(600)));
    let (tracks, _) = bench.tracks(second);
    let track = *tracks.first().expect("the current's track");
    assert_eq!(bench.tracks(first).0, tracks, "both recordings write the same track");
    settle(&mut h);
    stop_at(&bench, 5 * S);
    settle(&mut h);
    bench.clock.now_ns.store(7 * S, Ordering::SeqCst);
    settle(&mut h);
    assert_eq!(h.state().panel.error(), None);
    let marks = h.state().panel.not_recording(track);
    let [between] = marks.as_slice() else {
        panic!("between the recordings alone: {marks:?}")
    };
    after_to(*between, (2 * S, 4 * S));
}

/// The current stops at 2 s while the port records on: the current's mark grows with the session's time, the port has
/// none. Once the port stops too, at 6 s, the mark stays as long as it is.
#[test]
fn a_stopped_lanes_mark_grows_only_while_another_source_records() {
    let bench = Bench::new();
    let mut h = harness(bench.commands.clone());
    let run = bench.record(&["plug.current", "plug.port"]);
    bench.send(run, S, |pw0| pw0.plug().measure(Fixed::new(250)));
    let current = with_items(&bench, run);
    bench.send(run, S + S / 2, |pw0| pw0.plug().bring(PortState::Attached { contract: Fixed::new(5_000) }));
    let (tracks, _) = bench.tracks(run);
    let port = tracks.into_iter().find(|track| *track != current).expect("the port's track");
    settle(&mut h);
    stop_some_at(&bench, Some("plug.current"), 2 * S);
    settle(&mut h);
    for now_s in [4, 5] {
        bench.clock.now_ns.store(now_s * S, Ordering::SeqCst);
        settle(&mut h);
        let marks = h.state().panel.not_recording(current);
        let [since] = marks.as_slice() else {
            panic!("since the current stopped: {marks:?}")
        };
        after_to(*since, (2 * S, now_s * S));
        assert_eq!(h.state().panel.not_recording(port), [], "the port records on");
    }
    stop_at(&bench, 6 * S);
    settle(&mut h);
    bench.clock.now_ns.store(9 * S, Ordering::SeqCst);
    settle(&mut h);
    let marks = h.state().panel.not_recording(current);
    let [since] = marks.as_slice() else {
        panic!("up to where the port stopped: {marks:?}")
    };
    // the project ends past the tick of its last item, the stop at 6 s (eventfull TL-311)
    after_to(*since, (2 * S, 6 * S + 1));
    assert_eq!(h.state().panel.not_recording(port), [], "the port recorded to the end");
}

/// A view that let go of the live edge draws a recording's lanes and marks on without any input, and rests once
/// nothing records.
#[test]
fn a_view_off_the_live_edge_draws_on_only_while_a_source_records() {
    let bench = Bench::new();
    let mut h = harness(bench.commands.clone());
    bench.record(&["plug.current"]);
    settle(&mut h);
    give_puck(&h.ctx, Puck { pan_px_per_s: vec2(600.0, 0.0), zoom_per_s: 0.0 });
    rest(&mut h);
    assert!(!h.state().panel.follows(), "the pan let go of the live edge");
    assert!(next_frame(&h) <= Duration::from_secs(1), "a recording draws on: {:?}", next_frame(&h));
    stop_at(&bench, 2 * S);
    rest(&mut h);
    assert_eq!(next_frame(&h), Duration::MAX, "nothing records, nothing moves");
}

/// Steps the frames that glides, fades and reads take, with no input.
fn rest(h: &mut Harness<'_, State>) {
    h.run_steps(120);
}

/// How long the window sleeps when nothing happens.
fn next_frame(h: &Harness<'_, State>) -> Duration {
    h.output().viewport_output[&ViewportId::ROOT].repaint_delay
}
