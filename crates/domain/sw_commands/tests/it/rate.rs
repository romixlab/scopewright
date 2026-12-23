//! The rate of an events track through the gate (TL-17): the bursts of three clicks counted per window, new settings a
//! new run in place of the old, a filter on the bursts' peak through the snapshots the app passes in, the result found
//! again in a saved project.

use crate::Bench;
use crate::analyses::analysed;
use crate::bursts::{clicks, ended, shows};
use crate::project::at;
use crate::session::refused;
use std::path::Path;
use std::sync::LazyLock;
use sw_api::Scopewright as _;
use sw_api_types::{LookupError, RunId, TrackRef};
use sw_capture::eventfull_store::Store;
use sw_session_api::{
    Analyses as _, AnalysisKind, BurstsSettings, FIELD_PATH_MAX, FieldFilterOwned, JobStateOwned, Jobs as _, Project as _, RateInfoOwned,
    RateSettingsOwned, ResultLane, Session as _, SessionError,
};
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::Nanos;
use ww_snapshots::Resolver;

/// The snapshots a build of this workspace sees, from its `Cargo.lock` only: `exact_units`' for a burst's peak.
pub(crate) static SNAPSHOTS: LazyLock<Resolver> =
    LazyLock::new(|| Resolver::offline(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")));

/// Windows of 350 ms a step apart: the clicks at 600 ms, 800 ms and 1 s fall one into the window from 350 ms, two
/// into the one from 700 ms.
pub(crate) fn windows() -> RateSettingsOwned {
    RateSettingsOwned::every(Nanos::new(350_000_000), Nanos::new(350_000_000))
}

/// [windows] of the bursts whose peak is over `above`, as a ratio of full scale.
fn peak_over(above: f64) -> RateSettingsOwned {
    let field = MaxLen::<String, FIELD_PATH_MAX>::new("peak".to_owned()).expect("short");
    RateSettingsOwned {
        filter: Some(FieldFilterOwned { field, above: Some(above), below: None }),
        ..windows()
    }
}

/// The bursts of the bench's three clicks, found; their events track.
pub(crate) async fn bursts(bench: &Bench) -> TrackRef {
    let session = bench.served.session();
    let input = clicks(bench).await;
    let job = session
        .analyses()
        .start(&Bench::person(), input, Some(ResultLane(0)), BurstsSettings::DEFAULT.into())
        .await
        .expect("begun");
    assert_eq!(ended(bench, job).await, JobStateOwned::Done);
    let listed = analysed(&session, &Bench::person()).await.bursts;
    listed.first().expect("one result").output
}

/// Counts `input` with `settings` to the end; the rates `session.analyses.list` then lists.
pub(crate) async fn counted(bench: &Bench, input: TrackRef, settings: RateSettingsOwned) -> Vec<RateInfoOwned> {
    let session = bench.served.session();
    let job = session
        .analyses()
        .start(&Bench::person(), input, Some(ResultLane(0)), settings.into())
        .await
        .expect("begun");
    assert_eq!(ended(bench, job).await, JobStateOwned::Done);
    analysed(&session, &Bench::person()).await.rates
}

/// The counts the series track `output` holds in `store`.
fn counts(store: &Store, output: TrackRef) -> Vec<u32> {
    let held = store.read_run(output.run).expect("the result's run reads");
    let read = held.chain_of(output.track).samples::<u32>(output.track, None).expect("its samples read");
    read.runs.into_iter().flat_map(|run| run.values).collect()
}

#[tokio::test(start_paused = true)]
async fn the_bursts_are_counted_per_window_and_new_settings_count_them_again() {
    let bench = Bench::new();
    let session = bench.served.session();
    let cx = Bench::person();
    let input = bursts(&bench).await;
    let store = bench.commands.captures().store().clone();

    let listed = counted(&bench, input, windows()).await;
    let first = listed.first().cloned().expect("one result");
    assert_eq!((first.input, &first.settings, first.windows.get()), (input, &windows(), 2), "{first:?}");
    assert_eq!(counts(&store, first.output), [1, 2], "a click in the first window, two in the second");
    assert!(shows(&store, first.output.run), "the result shows over its track");

    let tenth = RateSettingsOwned::every(Nanos::new(100_000_000), Nanos::new(100_000_000));
    let listed = counted(&bench, input, tenth.clone()).await;
    assert_eq!(listed.len(), 1, "one per track");
    let second = listed.first().cloned().expect("one result");
    assert_eq!(counts(&store, second.output), [1, 0, 1, 0, 1], "windows of 100 ms from 600 ms to 1 s");
    assert_eq!((&second.settings, second.windows.get()), (&tenth, 5));
    assert!(!shows(&store, first.output.run), "the old run is gone");

    session.analyses().drop(&cx, input, AnalysisKind::Rate, ResultLane(0)).await.expect("dropped");
    assert!(analysed(&session, &cx).await.rates.is_empty(), "none left");
    assert!(!shows(&store, second.output.run), "its run is gone");
    assert_eq!(
        refused(session.analyses().drop(&cx, input, AnalysisKind::Rate, ResultLane(0)).await),
        Some(SessionError::NotFound)
    );
}

#[tokio::test(start_paused = true)]
async fn a_filter_on_the_peak_reads_it_by_the_snapshots_given() {
    let bench = Bench::new();
    let session = bench.served.session();
    let cx = Bench::person();
    let input = bursts(&bench).await;
    let store = bench.commands.captures().store().clone();

    let before = session.jobs().list(&cx).await.expect("the jobs");
    let reply = session.analyses().start(&cx, input, Some(ResultLane(0)), peak_over(0.25).into()).await;
    assert!(matches!(reply, Err(CallError::Common(_))), "no snapshots, no quantity field: {reply:?}");
    assert_eq!(session.jobs().list(&cx).await.expect("the jobs"), before, "no job started");

    bench.commands.set_snapshots(&SNAPSHOTS);
    let loud = counted(&bench, input, peak_over(0.25)).await;
    assert_eq!(
        counts(&store, loud.first().expect("one result").output),
        [1, 2],
        "each click peaks at half of full scale"
    );
    let louder = counted(&bench, input, peak_over(0.9)).await;
    assert_eq!(counts(&store, louder.first().expect("one result").output), [0, 0], "none over 0.9");
    let unknown = MaxLen::<String, FIELD_PATH_MAX>::new("loudness".to_owned()).expect("short");
    let filter = FieldFilterOwned { field: unknown, above: Some(0.1), below: None };
    let reply = session
        .analyses()
        .start(&cx, input, Some(ResultLane(0)), RateSettingsOwned { filter: Some(filter), ..windows() }.into())
        .await;
    assert!(matches!(reply, Err(CallError::Common(_))), "no such field: {reply:?}");
}

#[tokio::test(start_paused = true)]
async fn a_saved_project_opens_with_its_rates() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("ice.wwt");
    let cx = Bench::person();
    let input = {
        let bench = Bench::on_files();
        let input = bursts(&bench).await;
        counted(&bench, input, windows()).await;
        bench.served.session().project().save_as(&cx, at(&file)).await.expect("saved");
        input
    };

    let bench = Bench::on_files();
    let session = bench.served.session();
    session.open(&cx, at(&file)).await.expect("opened");
    let listed = analysed(&session, &cx).await.rates;
    let found = listed.first().cloned().expect("the saved result");
    assert_eq!(
        (found.input, &found.settings, found.job, found.windows.get()),
        (input, &windows(), None, 2),
        "{found:?}"
    );
    session.analyses().drop(&cx, input, AnalysisKind::Rate, ResultLane(0)).await.expect("dropped");
    assert!(analysed(&session, &cx).await.rates.is_empty(), "none left");
}

#[tokio::test(start_paused = true)]
async fn bad_settings_tapes_and_tracks_are_refused() {
    let bench = Bench::new();
    let session = bench.served.session();
    let cx = Bench::person();
    let sound = clicks(&bench).await;
    let input = bursts(&bench).await;
    let before = session.jobs().list(&cx).await.expect("the jobs");
    let field = |path: &str| MaxLen::<String, FIELD_PATH_MAX>::new(path.to_owned()).expect("short");
    let filtered = |field, above, below| RateSettingsOwned {
        filter: Some(FieldFilterOwned { field, above, below }),
        ..windows()
    };
    for bad in [
        RateSettingsOwned::every(Nanos::new(0), Nanos::new(1_000)),
        RateSettingsOwned::every(Nanos::new(1_000), Nanos::new(0)),
        filtered(field("peak"), None, None),
        filtered(field("peak"), Some(0.5), Some(0.25)),
        filtered(field("peak"), Some(f64::NAN), None),
        filtered(field("a..b"), Some(0.5), None),
        RateSettingsOwned::every(Nanos::new(1 << 17), Nanos::new(1)),
    ] {
        let reply = session.analyses().start(&cx, input, Some(ResultLane(0)), bad.clone().into()).await;
        assert!(matches!(reply, Err(CallError::Common(_))), "{bad:?}: {reply:?}");
    }
    let elsewhere = TrackRef { run: RunId { record: [9; 16], nonce: 9 }, ..input };
    let reply = session.analyses().start(&cx, elsewhere, Some(ResultLane(0)), windows().into()).await;
    assert_eq!(refused(reply), Some(SessionError::Lookup { lookup: LookupError::UnknownTape }));
    assert_eq!(
        refused(session.analyses().start(&cx, sound, Some(ResultLane(0)), windows().into()).await),
        Some(SessionError::NotEvents),
        "a series"
    );
    let no_track = TrackRef { track: sw_api_types::TrackId(0xdead), ..input };
    assert_eq!(
        refused(session.analyses().start(&cx, no_track, Some(ResultLane(0)), windows().into()).await),
        Some(SessionError::NotEvents)
    );
    assert_eq!(session.jobs().list(&cx).await.expect("the jobs"), before, "nothing refused starts a job");
}
