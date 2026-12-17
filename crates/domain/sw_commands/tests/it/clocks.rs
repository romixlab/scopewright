//! The clocks of a project's sessions (PLAT-19): a project recorded a day before and opened again places its tapes
//! by wall time, before the tapes recorded now.

use crate::project::at;
use crate::session::cycle;
use crate::{Bench, WALL_ZERO};
use sw_actors_api::Actors as _;
use sw_api::Scopewright as _;
use sw_api_types::{SessionTime, TimeRange};
use sw_commands::Tick;
use sw_session_api::{Session as _, TapeInfoOwned};
use ww_si::Nanos;

/// Nanoseconds in a day.
const DAY: i64 = 86_400_000_000_000;
/// The most two places of the same moment may differ by: 1 ms.
const SLACK: i64 = 1_000_000;

/// The tapes of the bench's session.
async fn tapes(bench: &Bench) -> Vec<TapeInfoOwned> {
    bench.served.session().tapes(&Bench::person()).await.expect("readable").into_inner()
}

/// Where `at` of a session whose tick 0 is `wall_zero` lies in UTC.
fn wall(wall_zero: Tick, at: SessionTime) -> i64 {
    wall_zero.0 + at.raw()
}

#[tokio::test(start_paused = true)]
async fn a_project_of_a_day_before_lies_a_day_before_the_tapes_of_now() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("yesterday.wwt");
    let before = Tick(WALL_ZERO.0 - DAY);
    let bench = Bench::on_files_at([1; 16], before);
    cycle(&bench).await;
    bench.served.session().save_as(&Bench::person(), at(&file)).await.expect("saved");
    let old = tapes(&bench).await.pop().expect("the tape of the day before");
    drop(bench);

    let bench = Bench::on_files_at([2; 16], WALL_ZERO);
    bench.served.session().open(&Bench::person(), at(&file)).await.expect("opened");
    cycle(&bench).await;
    let [then, now] = <[TapeInfoOwned; 2]>::try_from(tapes(&bench).await).expect("the two tapes");
    let (then_end, old_end) = (then.end.expect("closed"), old.end.expect("closed"));
    assert!(then_end < now.start, "no overlap: {then_end:?} before {:?}", now.start);
    assert!((wall(WALL_ZERO, then.start) - wall(before, old.start)).abs() <= SLACK, "start by wall time");
    assert!((wall(WALL_ZERO, then_end) - wall(before, old_end)).abs() <= SLACK, "end by wall time");

    let all = TimeRange::new(SessionTime::new(Nanos::new(i64::MIN)), SessionTime::new(Nanos::new(i64::MAX)));
    let acts = bench
        .served
        .actors()
        .acts(&Bench::person(), all.expect("a range"), None, 200)
        .await
        .expect("readable");
    let starts: Vec<_> = acts.iter().map(|act| act.span.start).collect();
    assert_eq!(starts.len(), 2, "the act of each day");
    assert!((wall(WALL_ZERO, starts[0]) - wall(before, old.start)).abs() <= SLACK, "the old act by wall time");
}
