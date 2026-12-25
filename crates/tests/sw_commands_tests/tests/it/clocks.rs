//! The clocks of a project's sessions (PLAT-19): a project recorded a day before and opened again places its runs
//! by wall time, before the runs recorded now; one saved before sessions had clocks is placed by its file's time.

use crate::project::at;
use crate::session::cycle;
use crate::{Bench, WALL_ZERO};
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};
use sw_actors_api::Actors as _;
use sw_api::Scopewright as _;
use sw_api_types::{SessionTime, TimeRange};
use sw_commands::Tick;
use sw_session_api::{Project as _, RunInfo, Session as _, TapeInfoOwned, Tapes as _};
use ww_si::Nanos;

/// Nanoseconds in a day.
const DAY: i64 = 86_400_000_000_000;
/// The most two places of the same moment may differ by: 1 ms.
const SLACK: i64 = 1_000_000;

/// The tapes of the bench's session.
async fn tapes(bench: &Bench) -> Vec<TapeInfoOwned> {
    bench.served.session().tapes().list(&Bench::person()).await.expect("readable").into_inner()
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
    bench.served.session().project().save_as(&Bench::person(), at(&file)).await.expect("saved");
    let old = *tapes(&bench).await.pop().expect("the tape of the day before").runs.last().expect("its run");
    drop(bench);

    let bench = Bench::on_files_at([2; 16], WALL_ZERO);
    bench.served.session().open(&Bench::person(), at(&file)).await.expect("opened");
    cycle(&bench).await;
    let [tape] = <[TapeInfoOwned; 1]>::try_from(tapes(&bench).await).expect("one tape gathers both days");
    let [then, now] = <[RunInfo; 2]>::try_from(tape.runs.into_inner()).expect("a run of each day");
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

/// A copy of the project 0.22 wrote, with one tape of one act, in `dir`, last written at `written` in UTC.
fn old_project(dir: &Path, written: Tick) -> PathBuf {
    let file = dir.join("0.22.wwt");
    std::fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/project-0.22.wwt"), &file).expect("copied");
    let since = Duration::from_nanos(u64::try_from(written.0).expect("after the epoch"));
    let copy = std::fs::File::options().write(true).open(&file).expect("the copy opens");
    copy.set_modified(UNIX_EPOCH + since).expect("its time is set");
    file
}

#[tokio::test(start_paused = true)]
async fn a_project_saved_before_clocks_is_placed_by_its_files_time() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let written = Tick(WALL_ZERO.0 - DAY);
    let file = old_project(dir.path(), written);
    let bench = Bench::on_files_at([2; 16], WALL_ZERO);
    bench.served.session().open(&Bench::person(), at(&file)).await.expect("opened");
    cycle(&bench).await;
    let [old, now] = <[TapeInfoOwned; 2]>::try_from(tapes(&bench).await).expect("the two tapes");
    assert_eq!((old.name.as_str(), old.estimated, now.estimated), ("old run", true, false));
    assert!((wall(WALL_ZERO, old.start) - written.0).abs() <= SLACK, "its end at the file's time");
    drop(bench);

    let file = dir.path().join("0.22.wwt");
    let bench = Bench::on_files_at([3; 16], Tick(WALL_ZERO.0 + DAY));
    bench.served.session().open(&Bench::person(), at(&file)).await.expect("opened again");
    let again = tapes(&bench).await.into_iter().next().expect("the old tape");
    let wall_then = wall(Tick(WALL_ZERO.0 + DAY), again.start);
    assert!((wall_then - written.0).abs() <= SLACK, "the estimate kept, not taken from the file's new time");
}
