//! A session of dated runs folds the gaps of at least `session.fold_from`, 10 min by default; one of undated runs
//! shows true time (FILE-13, TL-50).

use crate::idle::fresh;
use crate::record::Bench;
use crate::{harness, settle};
use eventfull_view::IdleMode;

/// A fresh session holds no dated run: its timeline shows true time. Its first recording dates it, and the timeline
/// folds the gaps of 10 min and more.
#[test]
fn a_recording_dates_the_session_and_its_gaps_fold_from_ten_minutes() {
    let (_clock, commands) = fresh();
    let mut h = harness(commands);
    settle(&mut h);
    let idle = h.state().panel.idle().expect("the view is drawn").0;
    assert_eq!(idle, IdleMode::TrueTime, "a session without a dated run shows true time");
    let bench = Bench::new();
    let mut h = harness(bench.commands.clone());
    settle(&mut h);
    bench.record(&["plug.current"]);
    settle(&mut h);
    let (idle, from) = h.state().panel.idle().expect("the view is drawn");
    assert_eq!(idle, IdleMode::Folded, "a recording is dated by its device");
    assert!((from.get() - 600.0).abs() < f64::EPSILON, "gaps fold from session.fold_from, 600 s: {from:?}");
}
