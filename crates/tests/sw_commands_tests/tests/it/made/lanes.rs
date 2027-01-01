//! Made tracks lie on the timeline as recorded ones do: as lanes while they fill and after, with the analyses over
//! them, and no further than their last item (SCR-1).

use super::{append, finish, item, items_as, make, one, track, tracks, volts, when};
use crate::Bench;
use crate::analyses::analysed;
use crate::bursts::ended;
use crate::project::at;
use std::time::Duration;
use sw_analyses_api::{Analyses as _, RateInfoOwned, RateSettingsOwned, ResultLane};
use sw_api::Scopewright as _;
use sw_api_types::TrackRef;
use sw_capture_api::{Capture as _, TrackFilterOwned, TrackKind};
use sw_commands::RunsExtent;
use sw_session_api::{History as _, JobId, JobStateOwned, Project as _, Session as _};
use ww_si::Nanos;

/// Nanoseconds in a millisecond.
const MS: i64 = 1_000_000;

/// Whether each track listed lies on the timeline.
async fn shown(bench: &Bench) -> Vec<bool> {
    let all = TrackFilterOwned { tape: None, source: None, name: None };
    let page = bench.served.capture().tracks(&Bench::person(), all, None, 50).await.expect("the tracks are listed");
    page.tracks.iter().map(|info| info.on_timeline).collect()
}

/// A track of 100 points, one each 10 ms from the start of the session.
async fn hundred(bench: &Bench) -> TrackRef {
    let made = one(bench, TrackKind::Points).await;
    let points = (0..100).map(|nth| item(nth * 10 * MS, volts(1.0))).collect();
    append(bench, made, points).await.expect("in order");
    made
}

/// Starts to count `input` per 100 ms, as the agent.
async fn count(bench: &Bench, input: TrackRef) -> JobId {
    let every = Nanos::new(100_000_000);
    let settings = RateSettingsOwned::every(every, every).into();
    let session = bench.served.session();
    session
        .analyses()
        .start(&Bench::agent(), input, Some(ResultLane(0)), settings)
        .await
        .expect("begun")
}

/// The rates the session lists.
async fn rates(bench: &Bench) -> Vec<RateInfoOwned> {
    analysed(&bench.served.session(), &Bench::person()).await.rates
}

#[tokio::test(start_paused = true)]
async fn made_tracks_are_lanes_while_they_fill_after_and_after_a_redo() {
    let bench = Bench::new();
    let asked = vec![track("rail", TrackKind::Points, "V"), track("steps", TrackKind::Spans, "")];
    let made = make(&bench, tracks(Some("sweep"), asked)).await;
    assert_eq!(shown(&bench).await, [true, true], "before the first item");
    append(&bench, made[0], vec![item(1, volts(1.0))]).await.expect("open");
    finish(&bench, made[0]).await.expect("its maker finishes it");
    assert_eq!(shown(&bench).await, [true, true], "once the run ended");
    let session = bench.served.session();
    session.history().undo(&Bench::agent()).await.expect("the agent's own entry");
    assert!(shown(&bench).await.is_empty(), "the undo takes them off");
    session.history().redo(&Bench::agent()).await.expect("the entry undone");
    assert_eq!(shown(&bench).await, [true, true], "and the redo brings them back");
}

#[tokio::test(start_paused = true)]
async fn a_rate_begun_while_the_run_is_open_stays_once_it_ended() {
    let bench = Bench::new();
    let made = hundred(&bench).await;
    let job = count(&bench, made).await;
    finish(&bench, made).await.expect("its maker finishes it");
    assert_eq!(ended(&bench, job).await, JobStateOwned::Done);
    let listed = rates(&bench).await;
    let [rate] = listed.as_slice() else {
        panic!("one rate: {listed:?}")
    };
    assert!(rate.windows.get() >= 9, "each window but the open one: {rate:?}");
    let summary = bench.served.capture().summary(&Bench::agent(), rate.output, None).await.expect("it reads");
    assert_eq!(summary.items.get(), rate.windows.get(), "the result still reads");
}

#[tokio::test(start_paused = true)]
async fn a_rate_begun_after_the_run_ended_stays_and_is_kept_with_the_project() {
    let bench = Bench::on_files();
    let (person, session) = (Bench::person(), bench.served.session());
    let made = hundred(&bench).await;
    finish(&bench, made).await.expect("its maker finishes it");
    assert_eq!(ended(&bench, count(&bench, made).await).await, JobStateOwned::Done);
    let output = rates(&bench).await[0].output;
    let file = bench.root.path().join("kept.wwt");
    session.project().save_as(&person, at(&file)).await.expect("saved");
    session.analyses().keep(&Bench::agent(), output).await.expect("kept");
    let store = bench.commands.captures().store().clone();
    assert!(!store.is_unsaved(output.run), "its data is in the project once the call answered");
    session.project().save(&person).await.expect("saved again");
    session.project().close(&person).await.expect("nothing left to save");
    session.open(&person, at(&file)).await.expect("the project opens again");
    assert_eq!(rates(&bench).await[0].output, output, "the same result, not computed again");
    assert_eq!(items_as(&bench, &person, made).await.len(), 100, "over the same track");
}

#[tokio::test(start_paused = true)]
async fn a_rate_whose_track_was_undone_says_why_it_leaves_nothing() {
    let bench = Bench::new();
    let made = hundred(&bench).await;
    let job = count(&bench, made).await;
    // the append is an entry of no history: the tracks' own is the last
    bench.served.session().history().undo(&Bench::agent()).await.expect("the agent's own entry");
    let state = ended(&bench, job).await;
    let JobStateOwned::Failed { error } = &state else {
        panic!("a job that leaves nothing is not done: {state:?}")
    };
    assert_eq!(error.as_str(), "the run it read is no longer on the timeline, so no result is kept");
    assert!(rates(&bench).await.is_empty());
}

/// Where the runs of the session lie, in ms: from, to, and whether one grows by itself.
fn extent(bench: &Bench) -> Option<(i64, Option<i64>, bool)> {
    let extent: Option<RunsExtent> = bench.commands.runs_extent();
    extent.map(|runs| (runs.start.raw() / MS, runs.end.map(|end| end.raw() / MS), runs.open))
}

#[tokio::test(start_paused = true)]
async fn an_open_run_reaches_to_its_last_item_and_holds_items_from_before_it() {
    let bench = Bench::on_files();
    tokio::time::advance(Duration::from_secs(600)).await;
    let made = one(&bench, TrackKind::Points).await;
    assert_eq!(extent(&bench), None, "a run without an item lies nowhere");
    append(&bench, made, vec![item(0, volts(1.0)), item(300 * MS, volts(2.0))]).await.expect("in order");
    tokio::time::advance(Duration::from_secs(420)).await;
    let held = Some((0, Some(300), false));
    assert_eq!(extent(&bench), held, "7 minutes on, it still ends with its last item");
    finish(&bench, made).await.expect("its maker finishes it");
    assert_eq!(extent(&bench), held, "and once it ended");
    let run = &super::tapes(&bench).await[0].runs[0];
    assert_eq!((run.start, run.end), (when(0), Some(when(300 * MS))), "the tape lists the run where its items are");

    let (person, session) = (Bench::person(), bench.served.session());
    let late = one(&bench, TrackKind::Points).await;
    append(&bench, late, vec![item(1_020_500 * MS, volts(1.0))]).await.expect("in order");
    tokio::time::advance(Duration::from_secs(420)).await;
    finish(&bench, late).await.expect("its maker finishes it");
    let held = Some((0, Some(1_020_500), false));
    assert_eq!(extent(&bench), held, "a run its script held open long after its last item");
    let file = bench.root.path().join("spans.wwt");
    session.project().save_as(&person, at(&file)).await.expect("saved");
    session.project().close(&person).await.expect("nothing left to save");
    session.open(&person, at(&file)).await.expect("the project opens again");
    assert_eq!(
        extent(&bench).map(|(from, to, _)| to.map(|to| to - from)),
        Some(Some(1_020_500)),
        "as long when opened again"
    );
}
