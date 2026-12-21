//! A session of dated runs folds the gaps of at least `session.fold_from`, 10 min by default; one of undated runs
//! shows true time (FILE-13, TL-50).

use crate::idle::fresh;
use crate::record::Bench;
use crate::{harness, settle};
use eventfull_time::Tick;
use eventfull_view::IdleMode;
use sw_api::Scopewright as _;
use sw_capture_api::Capture as _;
use wire_weaver::CallContext;
use ww_si::Fixed;

/// A fresh session holds no dated run: its timeline shows true time. Its first recording dates it, on a host clock
/// that was set, and the timeline folds the gaps of 10 min and more.
#[test]
fn a_recording_dates_the_session_and_its_gaps_fold_from_ten_minutes() {
    let (_clock, commands) = fresh();
    let mut h = harness(commands);
    settle(&mut h);
    let idle = h.state().panel.idle().expect("the view is drawn").0;
    assert_eq!(idle, IdleMode::TrueTime, "a session without a dated run shows true time");
    let unset = Bench::new();
    let mut h = harness(unset.commands.clone());
    settle(&mut h);
    unset.record(&["plug.current"]);
    settle(&mut h);
    let idle = h.state().panel.idle().expect("the view is drawn").0;
    assert_eq!(idle, IdleMode::TrueTime, "a host clock at the Unix epoch was never set: it dates nothing");
    assert_eq!(h.state().panel.wall_zero(), None, "the ruler reads session time");
    let bench = Bench::dated(MORNING_NS);
    let mut h = harness(bench.commands.clone());
    settle(&mut h);
    bench.record(&["plug.current"]);
    settle(&mut h);
    let (idle, from) = h.state().panel.idle().expect("the view is drawn");
    assert_eq!(idle, IdleMode::Folded, "a recording is dated by the host's clock");
    assert_eq!(h.state().panel.wall_zero(), Some(Tick(MORNING_NS)), "the ruler reads dates");
    assert!((from.get() - 600.0).abs() < f64::EPSILON, "gaps fold from session.fold_from, 600 s: {from:?}");
}

/// 2026-12-17 09:00:00 UTC, ns after the Unix epoch: where a dated session's time 0 stands.
const MORNING_NS: i64 = 1_797_498_000_000_000_000;

/// One day in ns.
const DAY_NS: i64 = 86_400_000_000_000;
/// One hour in ns.
const HOUR_NS: i64 = 3_600_000_000_000;
/// Between two samples of the current: five minutes, so a day's run of ten lasts 45 minutes.
const SAMPLE_NS: i64 = 300_000_000_000;
/// Frames the timeline takes to glide to the runs given: the theme's glide is well under a second at 60 frames a second.
const GLIDE_FRAMES: usize = 90;

/// One recording of the current a day, over three days: the timeline folds the gaps of a day between them, so each
/// day's run has its room.
#[test]
fn a_session_over_three_days_folds_its_gaps() {
    let bench = Bench::dated(MORNING_NS);
    let mut h = harness(bench.commands.clone());
    settle(&mut h);
    let mut runs = Vec::new();
    for from in [HOUR_NS, DAY_NS + 5 * HOUR_NS, 2 * DAY_NS + HOUR_NS / 2] {
        bench.clock.hold(from);
        let tape = bench.record(&["plug.current"]);
        for (nth, milliamps) in [80, 250, 900, 1_400, 1_250, 600, 620, 610, 600, 605].into_iter().enumerate() {
            let at = from + i64::try_from(nth).expect("few samples") * SAMPLE_NS;
            bench.send(tape, at, |pw0| pw0.plug().measure(Fixed::new(milliamps)));
        }
        bench
            .run(async { bench.commands.clone().served().capture().stop(&CallContext::local(), None).await })
            .expect("it records");
        runs.push(tape);
        settle(&mut h);
    }
    sw_timeline_ui::glide_to_runs(&h.ctx, &runs);
    h.run_steps(GLIDE_FRAMES);
    settle(&mut h);
    let (idle, _) = h.state().panel.idle().expect("the view is drawn");
    assert_eq!(idle, IdleMode::Folded, "the gaps of a day fold");
    assert_eq!(h.state().panel.error(), None);
    h.snapshot_options("three_days_folded", &sw_ui_testkit::snapshot_options());
}
