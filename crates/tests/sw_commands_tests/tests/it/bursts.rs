//! The bursts of a series track through the gate (TL-15): a job whose events track holds a span per burst, new
//! settings a new run in place of the old, the result found again in a saved project, and the presets listed.

use crate::Bench;
use crate::analyses::analysed;
use crate::project::at;
use crate::session::refused;
use crate::split::{a_round, converter};
use sw_analyses_api::{Analyses as _, AnalysisKind, AnalysisPresetOwned, AnalysisSettingsOwned, BurstsSettings, ResultLane, Thresholds};
use sw_api::Scopewright as _;
use sw_api_types::{LookupError, RunId, SessionTime, TrackRef};
use sw_capture::eventfull_store::{Store, describe};
use sw_session_api::{
    FilePathOwned, JobId, JobStateOwned, Jobs as _, PROJECT_PATH_MAX, Project as _, Session as _, SessionError, Tapes as _,
};
use sw_sound_testkit::Clip;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::Micros;

/// Samples a second of the clip.
const RATE: u32 = 48_000;
/// Where the clip's clicks start: after the background's 500 ms, 200 ms apart.
const CLICKS: [usize; 3] = [28_800, 38_400, 48_000];
/// Samples of the clip: 1.2 s.
const SAMPLES: usize = 57_600;
/// Samples of a click: 2 ms.
const CLICK: usize = 96;

/// A sound file of three clicks in a quiet noise opened as a run of the bench's session; its sound track.
pub(crate) async fn clicks(bench: &Bench) -> TrackRef {
    clicks_from(bench, None).await
}

/// [clicks], the run placed at `start` where one is given.
pub(crate) async fn clicks_from(bench: &Bench, start: Option<SessionTime>) -> TrackRef {
    let session = bench.served.session();
    let file = bench.root.path().join("crackle.wav");
    let samples = sw_sound_testkit::clicks(16, SAMPLES, &CLICKS, CLICK);
    Clip { rate: RATE, bytes: 2 }.wav(&file, &samples).expect("the clip written");
    let file = FilePathOwned(MaxLen::<String, PROJECT_PATH_MAX>::new(file.to_str().expect("text").to_owned()).expect("short"));
    let opened = session.tapes().open_sound(&Bench::person(), file, start, false).await.expect("opened");
    let run = bench.read(opened).await.run;
    let described = bench.commands.captures().store().described(run).expect("described");
    let def = described.tracks.values().find(|def| def.label == sw_sound::LABEL).expect("a sound track");
    TrackRef { run, track: describe::track_def_id(def) }
}

/// Lets the job run on the test's runtime until it ends; how it ended.
pub(crate) async fn ended(bench: &Bench, job: JobId) -> JobStateOwned {
    let session = bench.served.session();
    for _ in 0..100 {
        tokio::task::yield_now().await;
        let info = session.jobs().one(&Bench::person(), job).await.expect("the job is listed");
        if info.state != JobStateOwned::Running {
            return info.state;
        }
    }
    panic!("job {job:?} still runs");
}

/// The spans the events track `output` holds in `store`.
fn spans(store: &Store, output: TrackRef) -> u64 {
    let held = store.read_run(output.run).expect("the result's run reads");
    held.chain_of(output.track).event_reads(output.track).expect("its events read").len()
}

/// Whether `run` shows over a track of `store`.
pub(crate) fn shows(store: &Store, run: RunId) -> bool {
    store.snapshot().expect("a snapshot").layers.values().flatten().any(|layer| layer.run == run)
}

#[tokio::test(start_paused = true)]
async fn the_clicks_are_found_and_new_settings_find_them_again() {
    let bench = Bench::new();
    let session = bench.served.session();
    let cx = Bench::person();
    let input = clicks(&bench).await;
    let store = bench.commands.captures().store().clone();

    let job = session
        .analyses()
        .start(&cx, input, Some(ResultLane(0)), BurstsSettings::DEFAULT.into())
        .await
        .expect("begun");
    assert_eq!(ended(&bench, job).await, JobStateOwned::Done);
    let listed = analysed(&session, &cx).await.bursts;
    let first = listed.first().copied().expect("one result");
    assert_eq!((first.input, first.settings, first.job), (input, BurstsSettings::DEFAULT, Some(job)), "{first:?}");
    assert_eq!(first.found.get(), 3, "a burst per click");
    assert_eq!(spans(&store, first.output), 3, "a span per burst");
    assert!(shows(&store, first.output.run), "the result shows over its track");

    let deaf = BurstsSettings { level: Some(Thresholds::db(-3, -6)), ..BurstsSettings::DEFAULT };
    let rerun = session.analyses().start(&cx, input, Some(ResultLane(0)), deaf.into()).await.expect("begun again");
    assert_eq!(ended(&bench, rerun).await, JobStateOwned::Done);
    let listed = analysed(&session, &cx).await.bursts;
    assert_eq!(listed.len(), 1, "one per track");
    let second = listed.first().copied().expect("one result");
    assert_eq!((second.settings, second.job, second.found.get()), (deaf, Some(rerun), 0), "clicks under the level");
    assert!(!shows(&store, first.output.run), "the old run is gone");
    assert!(shows(&store, second.output.run), "the new one shows");

    session.analyses().drop(&cx, input, AnalysisKind::Bursts, ResultLane(0)).await.expect("dropped");
    assert!(analysed(&session, &cx).await.bursts.is_empty(), "none left");
    assert!(!shows(&store, second.output.run), "its run is gone");
    assert_eq!(
        refused(session.analyses().drop(&cx, input, AnalysisKind::Bursts, ResultLane(0)).await),
        Some(SessionError::NotFound)
    );
}

#[tokio::test(start_paused = true)]
async fn a_saved_project_opens_with_its_bursts() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("ice.wwt");
    let cx = Bench::person();
    let settings = BurstsSettings { gap: Micros::new(8_000), ..BurstsSettings::DEFAULT };
    let input = {
        let bench = Bench::on_files();
        let session = bench.served.session();
        let input = clicks(&bench).await;
        let job = session.analyses().start(&cx, input, Some(ResultLane(0)), settings.into()).await.expect("begun");
        assert_eq!(ended(&bench, job).await, JobStateOwned::Done);
        session.project().save_as(&cx, at(&file)).await.expect("saved");
        input
    };

    let bench = Bench::on_files();
    let session = bench.served.session();
    session.open(&cx, at(&file)).await.expect("opened");
    let listed = analysed(&session, &cx).await.bursts;
    let found = listed.first().copied().expect("the saved result");
    assert_eq!((found.input, found.settings, found.job, found.found.get()), (input, settings, None, 3), "{found:?}");
    session.analyses().drop(&cx, input, AnalysisKind::Bursts, ResultLane(0)).await.expect("dropped");
    assert!(analysed(&session, &cx).await.bursts.is_empty(), "none left");
}

#[tokio::test(start_paused = true)]
async fn bad_settings_tapes_and_channels_are_refused() {
    let bench = Bench::new();
    let session = bench.served.session();
    let cx = Bench::person();
    let input = clicks(&bench).await;
    let default = BurstsSettings::DEFAULT;
    for bad in [
        BurstsSettings { level: None, ratio: None, ..default },
        BurstsSettings { ratio: Some(Thresholds::db(6, 12)), ..default },
        BurstsSettings { short: Micros::new(600_000), ..default },
        BurstsSettings { gap: Micros::new(0), ..default },
        BurstsSettings { fft: ww_si::Count::new(1000), ..default },
    ] {
        let reply = session.analyses().start(&cx, input, Some(ResultLane(0)), bad.into()).await;
        assert!(matches!(reply, Err(CallError::Common(_))), "{bad:?}: {reply:?}");
    }
    let elsewhere = TrackRef { run: RunId { record: [9; 16], nonce: 9 }, ..input };
    let reply = session.analyses().start(&cx, elsewhere, Some(ResultLane(0)), default.into()).await;
    assert_eq!(refused(reply), Some(SessionError::Lookup { lookup: LookupError::UnknownTape }));
    let no_track = TrackRef { track: sw_api_types::TrackId(0xdead), ..input };
    assert_eq!(
        refused(session.analyses().start(&cx, no_track, Some(ResultLane(0)), default.into()).await),
        Some(SessionError::NotSeries)
    );
    let second_channel = BurstsSettings { channel: 1, ..default };
    assert_eq!(
        refused(session.analyses().start(&cx, input, Some(ResultLane(0)), second_channel.into()).await),
        Some(SessionError::NotSeries)
    );
    let jobs = session.jobs().list(&cx).await.expect("the jobs");
    assert!(
        jobs.iter().all(|job| job.path.as_str() == "session.tapes.open_sound"),
        "nothing refused starts a job: {jobs:?}"
    );
}

/// A preset of the app's settings named `name`, of the defaults but for `gap`.
fn preset(name: &str, gap: u32) -> sw_settings::BurstsPreset {
    let clicks = sw_settings::BurstsSettings::default().presets.pop().expect("the defaults have presets");
    sw_settings::BurstsPreset { name: name.to_owned(), gap: Micros::new(gap), ..clicks }
}

#[tokio::test(start_paused = true)]
async fn the_presets_of_the_settings_are_listed() {
    let bench = Bench::new();
    let session = bench.served.session();
    let cx = Bench::person();
    assert!(
        session.analyses().presets(&cx).await.expect("the presets").is_empty(),
        "none before the app gives them"
    );
    let presets = vec![preset("Ice", 2_000), preset("No gap", 0), preset(&"x".repeat(65), 2_000)];
    let left_out = bench.commands.use_bursts_presets(&sw_settings::BurstsSettings { presets });
    let names: Vec<_> = left_out.iter().map(|out| out.name.len()).collect();
    assert_eq!(names, [6, 65], "{left_out:?}");
    let listed = session.analyses().presets(&cx).await.expect("the presets");
    let gap = |p: &AnalysisPresetOwned| match p.settings {
        AnalysisSettingsOwned::Bursts(settings) => settings.gap.get(),
        _ => panic!("a bursts preset: {p:?}"),
    };
    let listed: Vec<_> = listed.iter().map(|p| (p.name.as_str(), gap(p))).collect();
    assert_eq!(listed, [("Ice", 2_000)], "settings refused and long names are left out");
}

/// Bursts of a series still recorded are found in the samples its writer has not sealed, not chunk by chunk (TL-300).
#[tokio::test(start_paused = true)]
async fn bursts_follow_a_recording_before_it_seals() {
    let bench = Bench::new();
    let session = bench.served.session();
    let cx = Bench::person();
    let (capture, mut writer, input) = converter(&bench, 1);
    // at 1 kHz: 20 ms of a loud tone after the background's 500 ms, then 480 ms of silence
    let quiet = |count: usize| vec![0_i16; count];
    let click: Vec<i16> = [20_000, -20_000].repeat(10);
    writer.push_samples(&[quiet(1_000), click.clone(), quiet(480)].concat()).expect("written");

    let settings = BurstsSettings {
        short: Micros::new(2_000),
        ratio: None,
        ..BurstsSettings::DEFAULT
    };
    let job = session.analyses().start(&cx, input, None, settings.into()).await.expect("started");
    a_round().await;
    let output = analysed(&session, &cx).await.bursts.first().expect("a result").output;
    let store = bench.commands.captures().store().clone();
    assert_eq!(spans(&store, output), 1, "the burst before anything seals");

    writer.push_samples(&[click, quiet(480)].concat()).expect("written");
    a_round().await;
    assert_eq!(spans(&store, output), 2, "the next one follows");
    assert_eq!(session.jobs().one(&cx, job).await.expect("listed").state, JobStateOwned::Running);

    drop(writer);
    capture.close().expect("closed");
    assert_eq!(ended(&bench, job).await, JobStateOwned::Done);
    assert_eq!(spans(&store, output), 2, "each burst once");
}
