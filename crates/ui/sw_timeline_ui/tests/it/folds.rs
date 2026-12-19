//! A session of dated runs folds the gaps of at least `session.fold_from`, 10 min by default; one of undated runs
//! shows true time (FILE-13, TL-50).

use crate::idle::fresh;
use crate::record::Bench;
use crate::{harness, settle};
use eventfull_time::Tick;
use eventfull_view::IdleMode;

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
