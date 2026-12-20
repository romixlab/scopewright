//! The filter tracks of an events track through the gate (TL-263): the bursts of three clicks whose peak passes, copied
//! whole to a track of their own named by its label, through the snapshots the app passes in; the result found again
//! in a saved project.

use crate::Bench;
use crate::analyses::analysed;
use crate::bursts::{ended, shows};
use crate::project::at;
use crate::rate::{SNAPSHOTS, bursts};
use crate::session::refused;
use sw_api::Scopewright as _;
use sw_capture::eventfull_store::{Store, describe};
use sw_session_api::{
    Analyses as _, AnalysisKind, FIELD_PATH_MAX, FILTER_LABEL_MAX, FieldFilterOwned, FilterInfoOwned, FilterSettingsOwned, JobStateOwned,
    Jobs as _, Project as _, ResultLane, Session as _, SessionError,
};
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;

/// The bursts whose peak is over `above`, as a ratio of full scale, on a track labelled `label`.
fn peak_over(above: f64, label: Option<&str>) -> FilterSettingsOwned {
    let field = MaxLen::<String, FIELD_PATH_MAX>::new("peak".to_owned()).expect("short");
    let label = label.map(|l| MaxLen::<String, FILTER_LABEL_MAX>::new(l.to_owned()).expect("short"));
    FilterSettingsOwned {
        filter: FieldFilterOwned { field, above: Some(above), below: None },
        label,
    }
}

/// Filters `input` with `settings` on lane `lane` to the end; the filters `session.analyses.list` then lists.
async fn filtered(bench: &Bench, input: sw_api_types::TrackRef, (lane, settings): (u32, FilterSettingsOwned)) -> Vec<FilterInfoOwned> {
    let session = bench.served.session();
    let job = session
        .analyses()
        .start(&Bench::person(), input, Some(ResultLane(lane)), settings.into())
        .await
        .expect("begun");
    assert_eq!(ended(bench, job).await, JobStateOwned::Done);
    analysed(&session, &Bench::person()).await.filters
}

/// The label of the result's track and the events it holds, from `store`.
fn written(store: &Store, found: &FilterInfoOwned) -> (String, u64) {
    let described = store.described(found.output.run).expect("the result's run");
    let def = described.track_by_id(found.output.track).expect("its track");
    assert_eq!(describe::track_def_id(def), found.output.track);
    let held = store.read_run(found.output.run).expect("the result's run reads");
    let sealed = held.chain_of(found.output.track).sealed_end(found.output.track).expect("its end");
    (def.label.clone(), sealed.items)
}

#[tokio::test(start_paused = true)]
async fn the_bursts_that_pass_are_copied_to_a_lane_of_their_own() {
    let bench = Bench::new();
    let session = bench.served.session();
    let cx = Bench::person();
    let input = bursts(&bench).await;
    let store = bench.commands.captures().store().clone();

    let reply = session.analyses().start(&cx, input, Some(ResultLane(0)), peak_over(0.25, None).into()).await;
    assert!(matches!(reply, Err(CallError::Common(_))), "no snapshots, no quantity field: {reply:?}");

    bench.commands.set_snapshots(&SNAPSHOTS);
    let listed = filtered(&bench, input, (0, peak_over(0.25, Some("Loud clicks")))).await;
    let loud = listed.first().cloned().expect("one result");
    assert_eq!((loud.input, loud.events.get()), (input, 3), "each click peaks at half of full scale");
    assert_eq!(written(&store, &loud), ("Loud clicks".to_owned(), 3), "the label names the track");
    assert!(shows(&store, loud.output.run), "the result shows over its track");

    let listed = filtered(&bench, input, (1, peak_over(0.9, None))).await;
    assert_eq!(listed.len(), 2, "a lane each");
    let none = listed.iter().find(|f| f.lane == ResultLane(1)).cloned().expect("the second lane");
    let (label, events) = written(&store, &none);
    assert_eq!((none.events.get(), events), (0, 0), "none over 0.9");
    assert!(label.ends_with(" filtered"), "the input's label and filtered: {label}");
    assert!(!shows(&store, none.output.run), "nothing passed, nothing shown");

    session.analyses().drop(&cx, input, AnalysisKind::Filter, ResultLane(0)).await.expect("dropped");
    assert!(!shows(&store, loud.output.run), "its run is gone");
    assert_eq!(analysed(&session, &cx).await.filters.len(), 1, "the other lane stays");
    assert_eq!(
        refused(session.analyses().drop(&cx, input, AnalysisKind::Filter, ResultLane(0)).await),
        Some(SessionError::NotFound)
    );
}

#[tokio::test(start_paused = true)]
async fn a_saved_project_opens_with_its_filters() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("ice.wwt");
    let cx = Bench::person();
    let settings = peak_over(0.25, Some("Loud clicks"));
    let input = {
        let bench = Bench::on_files();
        bench.commands.set_snapshots(&SNAPSHOTS);
        let input = bursts(&bench).await;
        filtered(&bench, input, (0, settings.clone())).await;
        bench.served.session().project().save_as(&cx, at(&file)).await.expect("saved");
        input
    };

    let bench = Bench::on_files();
    bench.commands.set_snapshots(&SNAPSHOTS);
    let session = bench.served.session();
    session.open(&cx, at(&file)).await.expect("opened");
    let listed = analysed(&session, &cx).await.filters;
    let found = listed.first().cloned().expect("the saved result");
    assert_eq!(
        (found.input, &found.settings, found.job, found.events.get()),
        (input, &settings, None, 3),
        "{found:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn bad_filters_and_labels_are_refused() {
    let bench = Bench::new();
    bench.commands.set_snapshots(&SNAPSHOTS);
    let session = bench.served.session();
    let cx = Bench::person();
    let input = bursts(&bench).await;
    let before = session.jobs().list(&cx).await.expect("the jobs");
    let field = |path: &str| MaxLen::<String, FIELD_PATH_MAX>::new(path.to_owned()).expect("short");
    let with = |field, above, below| FilterSettingsOwned { filter: FieldFilterOwned { field, above, below }, label: None };
    for bad in [
        with(field("peak"), None, None),
        with(field("peak"), Some(0.5), Some(0.25)),
        with(field("peak"), Some(f64::NAN), None),
        with(field("a..b"), Some(0.5), None),
        with(field("loudness"), Some(0.1), None),
        peak_over(0.25, Some("")),
    ] {
        let reply = session.analyses().start(&cx, input, Some(ResultLane(0)), bad.clone().into()).await;
        assert!(matches!(reply, Err(CallError::Common(_))), "{bad:?}: {reply:?}");
    }
    assert_eq!(session.jobs().list(&cx).await.expect("the jobs"), before, "nothing refused starts a job");
}
