//! A lane marks the time its stream did not record (TL-276): between two recordings and after the last one stopped,
//! up to the session's time, so a stretch without data reads apart from one where nothing recorded.

use crate::record::Bench;
use crate::{harness, settle};
use std::sync::atomic::Ordering;
use sw_api::Scopewright as _;
use sw_capture::TickSpan;
use sw_capture_api::Capture as _;
use wire_weaver::CallContext;
use ww_si::Fixed;

const S: i64 = 1_000_000_000;

/// Stops what `bench` records at `at_ns` of session time.
fn stop_at(bench: &Bench, at_ns: i64) {
    bench.clock.now_ns.store(at_ns, Ordering::SeqCst);
    let served = bench.commands.clone().served();
    bench
        .run(async { served.capture().stop(&CallContext::local(), None).await })
        .expect("a recording runs");
}

/// Asserts that `got` starts within 10 ms after `from_ns` and ends at `to_ns`.
fn after_to(got: TickSpan, (from_ns, to_ns): (i64, i64)) {
    assert!(
        (from_ns..=from_ns + S / 100).contains(&got.start().0),
        "starts where the recording stopped: {got:?}"
    );
    assert_eq!(got.end().0, to_ns, "ends where the next recording starts or at the session's time: {got:?}");
}

/// The panel draws while a stream records from 0 to 2 s and again from 4 s to 5 s; at 7 s its lane marks 2 s to 4 s
/// and 5 s to 7 s as not recording.
#[test]
fn a_lane_marks_the_time_between_recordings_and_since_the_last_as_not_recording() {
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
    let [between, since] = marks.as_slice() else {
        panic!("between the recordings and since the last: {marks:?}")
    };
    after_to(*between, (2 * S, 4 * S));
    after_to(*since, (5 * S, 7 * S));
}
