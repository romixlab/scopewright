//! The heat maps of an events track through the gate (TL-264): the bursts of three clicks counted per bin of their peak
//! and per window, through the snapshots the app passes in, as a grid track named by its label; the result found again
//! in a saved project.

use crate::Bench;
use crate::analyses::analysed;
use crate::bursts::{ended, shows};
use crate::project::at;
use crate::rate::{SNAPSHOTS, bursts};
use crate::session::refused;
use sw_api::Scopewright as _;
use sw_api_types::TrackRef;
use sw_capture::eventfull_store::read::GridValues;
use sw_capture::eventfull_store::{Store, describe};
use sw_session_api::{
    Analyses as _, AnalysisKind, HEAT_MAP_FIELD_MAX, HEAT_MAP_LABEL_MAX, HeatMapInfoOwned, HeatMapSettingsOwned, JobStateOwned, Jobs as _,
    Project as _, ResultLane, Session as _, SessionError,
};
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::{Count, Nanos};

/// The bursts' peaks in 4 bins of 0.3 of full scale from 0, per window of 350 ms a step apart: the clicks at
/// 600 ms, 800 ms and 1 s fall one into the window from 350 ms, two into the one from 700 ms. The track is labelled
/// `label`.
fn peaks(label: Option<&str>) -> HeatMapSettingsOwned {
    HeatMapSettingsOwned {
        window: Nanos::new(350_000_000),
        step: Nanos::new(350_000_000),
        field: MaxLen::<String, HEAT_MAP_FIELD_MAX>::new("peak".to_owned()).expect("short"),
        origin: 0,
        width: 3,
        bins: Count::new(4),
        pow10: -1,
        label: label.map(|l| MaxLen::<String, HEAT_MAP_LABEL_MAX>::new(l.to_owned()).expect("short")),
        low_end_on_top: false,
    }
}

/// Counts `input` with `settings` on lane `lane` to the end; the heat maps `session.analyses.list` then lists.
async fn counted(bench: &Bench, input: TrackRef, (lane, settings): (u32, HeatMapSettingsOwned)) -> Vec<HeatMapInfoOwned> {
    let session = bench.served.session();
    let job = session
        .analyses()
        .start(&Bench::person(), input, Some(ResultLane(lane)), settings.into())
        .await
        .expect("begun");
    assert_eq!(ended(bench, job).await, JobStateOwned::Done);
    analysed(&session, &Bench::person()).await.heat_maps
}

/// The label of the grid track `output` and its cells, a row per time step, from `store`.
fn cells(store: &Store, output: TrackRef) -> (String, Vec<Vec<u32>>) {
    let described = store.described(output.run).expect("the result's run");
    let def = described.track_by_id(output.track).expect("its track");
    assert_eq!(describe::track_def_id(def), output.track);
    let held = store.read_run(output.run).expect("the result's run reads");
    let chain = held.chain_of(output.track);
    let index = chain.grid_index(output.track).expect("a grid");
    let bins = index.shape().axes[0].extent.0;
    let steps = index.items();
    let mut rows = vec![vec![u32::MAX; bins as usize]; (steps.end - steps.start) as usize];
    let visit = chain
        .grid_cells::<u32>(&index, i64::MIN..i64::MAX, std::slice::from_ref(&(0..bins)), 0, |c| {
            let GridValues::Cells(values) = c.values else {
                panic!("level 0 is cells")
            };
            let cells = c.cells[0].clone();
            for k in 0..c.count as usize {
                let row = &mut rows[(c.first_item - steps.start) as usize + k];
                row[cells.start as usize..cells.end as usize].copy_from_slice(&values[k * cells.len()..(k + 1) * cells.len()]);
            }
        })
        .expect("the cells read");
    assert_eq!(visit.unread, 0, "every chunk reads");
    (def.label.clone(), rows)
}

#[tokio::test(start_paused = true)]
async fn the_bursts_are_counted_per_bin_of_their_peak_and_per_window() {
    let bench = Bench::new();
    let session = bench.served.session();
    let cx = Bench::person();
    let input = bursts(&bench).await;
    let store = bench.commands.captures().store().clone();

    let reply = session.analyses().start(&cx, input, Some(ResultLane(0)), peaks(None).into()).await;
    assert!(matches!(reply, Err(CallError::Common(_))), "no snapshots, no quantity field: {reply:?}");

    bench.commands.set_snapshots(&SNAPSHOTS);
    let listed = counted(&bench, input, (0, peaks(Some("Clicks per peak")))).await;
    let first = listed.first().cloned().expect("one result");
    let want = vec![vec![0, 1, 0, 0], vec![0, 2, 0, 0]];
    assert_eq!(
        cells(&store, first.output),
        ("Clicks per peak".to_owned(), want),
        "each click peaks at half of full scale, in the bin from 0.3"
    );
    assert_eq!((first.input, first.steps.get()), (input, 2), "{first:?}");
    assert!(shows(&store, first.output.run), "the result shows over its track");

    let low = HeatMapSettingsOwned { width: 1, bins: Count::new(2), pow10: -2, ..peaks(None) };
    let listed = counted(&bench, input, (1, low)).await;
    assert_eq!(listed.len(), 2, "a lane each");
    let second = listed.iter().find(|h| h.lane == ResultLane(1)).cloned().expect("the second lane");
    let (label, rows) = cells(&store, second.output);
    assert_eq!(rows, [[0, 0], [0, 0]], "a peak of 0.5 is past bins of 0.01");
    assert!(label.ends_with("peak histogram"), "the input's label, the field and histogram: {label}");

    session.analyses().drop(&cx, input, AnalysisKind::HeatMap, ResultLane(0)).await.expect("dropped");
    assert!(!shows(&store, first.output.run), "its run is gone");
    assert_eq!(analysed(&session, &cx).await.heat_maps.len(), 1, "the other lane stays");
    assert_eq!(
        refused(session.analyses().drop(&cx, input, AnalysisKind::HeatMap, ResultLane(0)).await),
        Some(SessionError::NotFound)
    );
}

#[tokio::test(start_paused = true)]
async fn a_saved_project_opens_with_its_heat_maps_drawn_as_made() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("ice.wwt");
    let cx = Bench::person();
    let settings = HeatMapSettingsOwned { low_end_on_top: true, ..peaks(Some("Clicks per peak")) };
    let input = {
        let bench = Bench::on_files();
        bench.commands.set_snapshots(&SNAPSHOTS);
        let input = bursts(&bench).await;
        counted(&bench, input, (0, settings.clone())).await;
        bench.served.session().project().save_as(&cx, at(&file)).await.expect("saved");
        input
    };

    let bench = Bench::on_files();
    bench.commands.set_snapshots(&SNAPSHOTS);
    let session = bench.served.session();
    session.open(&cx, at(&file)).await.expect("opened");
    let listed = analysed(&session, &cx).await.heat_maps;
    let found = listed.first().cloned().expect("the saved result");
    assert_eq!(
        (found.input, &found.settings, found.job, found.steps.get()),
        (input, &settings, None, 2),
        "found as made, its low end on top too (TL-267): {found:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn bad_bins_fields_and_labels_are_refused() {
    let bench = Bench::new();
    bench.commands.set_snapshots(&SNAPSHOTS);
    let session = bench.served.session();
    let cx = Bench::person();
    let input = bursts(&bench).await;
    let before = session.jobs().list(&cx).await.expect("the jobs");
    let field = |path: &str| MaxLen::<String, HEAT_MAP_FIELD_MAX>::new(path.to_owned()).expect("short");
    for bad in [
        HeatMapSettingsOwned { bins: Count::new(0), ..peaks(None) },
        HeatMapSettingsOwned { bins: Count::new(1 << 17), ..peaks(None) },
        HeatMapSettingsOwned { width: 0, ..peaks(None) },
        HeatMapSettingsOwned { pow10: 100, ..peaks(None) },
        HeatMapSettingsOwned { step: Nanos::new(0), ..peaks(None) },
        HeatMapSettingsOwned { field: field("a..b"), ..peaks(None) },
        HeatMapSettingsOwned { field: field("loudness"), ..peaks(None) },
        peaks(Some("")),
    ] {
        let reply = session.analyses().start(&cx, input, Some(ResultLane(0)), bad.clone().into()).await;
        assert!(matches!(reply, Err(CallError::Common(_))), "{bad:?}: {reply:?}");
    }
    assert_eq!(session.jobs().list(&cx).await.expect("the jobs"), before, "nothing refused starts a job");
}
