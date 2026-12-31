//! The spectrogram of a sound track through the gate (TL-10): a job whose run shows as it grows, new settings a new
//! run in place of the old, a dropped spectrogram's run hidden, a saved one listed again on open (TL-13), and one still
//! computed at a save computed again on open.

use crate::analyses::analysed;
use crate::project::at;
use crate::session::refused;
use crate::split::{CHANNELS, a_round, converter, samples};
use crate::{Bench, TokioTasks};
use std::sync::Arc;
use sw_analyses_api::{Analyses as _, AnalysisKind, ResultLane, SpectrogramInfo, SpectrogramSettings, SpectrumEngine};
use sw_api::Scopewright as _;
use sw_api_types::{LookupError, RunId, TrackRef};
use sw_capture::eventfull_store::{Store, describe};
use sw_session_api::{
    FilePathOwned, JobId, JobStateOwned, Jobs as _, PROJECT_PATH_MAX, Project as _, Session as _, SessionError, SpectrumWindow, Tapes as _,
};
use sw_session_host::HeldTasks;
use sw_sound_testkit::Clip;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::Count;

/// Samples of the clip: 50 ms at 192 kHz.
const SAMPLES: u32 = 9600;

/// Settings small enough for a short clip: 1024 points, half of them shared.
pub(crate) const SMALL: SpectrogramSettings = SpectrogramSettings {
    fft: Count::new(1024),
    overlap: Count::new(512),
    engine: SpectrumEngine::Exact,
    ..SpectrogramSettings::DEFAULT
};

/// A sound file of a sawtooth opened as a run of the bench's session; its sound track.
pub(crate) async fn sound(bench: &Bench) -> TrackRef {
    sound_named(bench, "ice.wav").await
}

/// A sound file named `name`, a sawtooth, opened as a run of the bench's session; its sound track.
pub(crate) async fn sound_named(bench: &Bench, name: &str) -> TrackRef {
    let session = bench.served.session();
    let file = bench.root.path().join(name);
    let samples: Vec<i64> = sw_sound_testkit::saw(16).take(usize::try_from(SAMPLES).expect("a few")).collect();
    Clip { rate: 192_000, bytes: 2 }.wav(&file, &samples).expect("the clip written");
    let file = FilePathOwned(MaxLen::<String, PROJECT_PATH_MAX>::new(file.to_str().expect("text").to_owned()).expect("short"));
    let opened = session.tapes().open_sound(&Bench::person(), file, None, false).await.expect("opened");
    let run = bench.read(opened).await.run;
    let described = bench.commands.captures().store().described(run).expect("described");
    let def = described.tracks.values().find(|def| def.label == sw_sound::LABEL).expect("a sound track");
    TrackRef { run, track: describe::track_def_id(def) }
}

/// The sound track of the bench's session, as an opened project holds it.
pub(crate) fn sound_of(bench: &Bench) -> TrackRef {
    let store = bench.commands.captures().store().clone();
    let runs: Vec<RunId> = store.project().state().runs.keys().copied().collect();
    let sound = runs.into_iter().find_map(|run| {
        let described = store.described(run).ok()?;
        let def = described.tracks.values().find(|def| def.label == sw_sound::LABEL)?;
        Some(TrackRef { run, track: describe::track_def_id(def) })
    });
    sound.expect("a sound track")
}

/// Whether `run`, a spectrogram left out of saves by default (TL-230), was discarded: nothing of it is kept.
fn discarded(store: &Store, run: RunId) -> bool {
    !store.is_unsaved(run) && !store.project().state().runs.contains_key(&run) && !shows(store, run)
}

/// Whether `run` shows over a track of `store`.
pub(crate) fn shows(store: &Store, run: RunId) -> bool {
    store.snapshot().expect("a snapshot").layers.values().flatten().any(|layer| layer.run == run)
}

#[tokio::test(start_paused = true)]
async fn a_spectrogram_shows_and_new_settings_replace_it() {
    let bench = Bench::new();
    let session = bench.served.session();
    let cx = Bench::person();
    let input = sound(&bench).await;
    let store = bench.commands.captures().store().clone();

    let job = session.analyses().start(&cx, input, Some(ResultLane(0)), SMALL.into()).await.expect("begun");
    assert_eq!(bench.ended(job).await, JobStateOwned::Done);
    assert_eq!(session.jobs().one(&cx, job).await.expect("listed").done.get(), 1000, "all of it");
    let listed = analysed(&session, &cx).await.spectrograms;
    let first = listed.first().copied().expect("one spectrogram");
    assert_eq!((first.input, first.settings, first.job), (input, SMALL, Some(job)), "{first:?}");
    let output = first.output;
    assert!(shows(&store, output.run), "the result shows over its track");

    let wider = SpectrogramSettings { fft: Count::new(2048), overlap: Count::new(1024), ..SMALL };
    let rerun = session.analyses().start(&cx, input, Some(ResultLane(0)), wider.into()).await.expect("begun again");
    assert_eq!(bench.ended(rerun).await, JobStateOwned::Done);
    let listed = analysed(&session, &cx).await.spectrograms;
    assert_eq!(listed.len(), 1, "one per track");
    let second = listed.first().copied().expect("one spectrogram");
    assert_eq!((second.settings, second.job), (wider, Some(rerun)), "the new settings");
    assert!(discarded(&store, output.run), "the old run is gone");
    let second = second.output;
    assert!(shows(&store, second.run), "the new one shows");

    session
        .analyses()
        .drop(&cx, input, AnalysisKind::Spectrogram, ResultLane(0))
        .await
        .expect("dropped");
    assert!(analysed(&session, &cx).await.spectrograms.is_empty(), "none left");
    assert!(discarded(&store, second.run), "its run is gone");
    assert_eq!(
        refused(session.analyses().drop(&cx, input, AnalysisKind::Spectrogram, ResultLane(0)).await),
        Some(SessionError::NotFound)
    );
}

/// The time steps of grid track `output` a reader finds now, those not sealed yet included.
fn steps(store: &Store, output: TrackRef) -> u64 {
    let held = store.read_run(output.run).expect("the result reads");
    let items = held.chain_of(output.track).grid_index(output.track).expect("a grid").items();
    items.end - items.start
}

/// A series that is no sound, a converter's samples still recorded, gets its lane before a frame is whole, and time
/// steps as soon as its samples make them, though the recording has sealed nothing (TL-315).
#[tokio::test(start_paused = true)]
async fn a_converters_spectrogram_follows_its_recording_before_anything_seals() {
    let bench = Bench::new();
    let session = bench.served.session();
    let cx = Bench::person();
    let store = bench.commands.captures().store().clone();
    let (capture, mut writer, input) = converter(&bench, CHANNELS);
    writer.push_samples(&samples(0..10)).expect("written");

    let settings = SpectrogramSettings { channel: 2, ..SMALL };
    let job = session.analyses().start(&cx, input, Some(ResultLane(0)), settings.into()).await.expect("begun");
    a_round().await;
    let output = analysed(&session, &cx).await.spectrograms.first().expect("one spectrogram").output;
    assert!(shows(&store, output.run), "the lane is there before a frame is whole");
    assert_eq!(steps(&store, output), 0, "no frame is whole yet");

    writer.push_samples(&samples(10..4_096)).expect("written");
    a_round().await;
    let first = steps(&store, output);
    assert!(first > 0, "time steps before anything seals");
    writer.push_samples(&samples(4_096..8_192)).expect("written");
    a_round().await;
    assert!(steps(&store, output) > first, "it follows the recording");
    let running = session.jobs().one(&cx, job).await.expect("listed").state;
    assert_eq!(running, JobStateOwned::Running, "it goes on as long as the recording");

    drop(writer);
    capture.close().expect("closed");
    assert_eq!(bench.ended(job).await, JobStateOwned::Done, "it ends with the recording");
}

/// Two sound tracks each get the spectrogram's own lane, neither hiding the other's; a rerun of one touches only its
/// own (eventfull's AX-27: a result track's identity takes its input's, so two inputs of one label are two tracks).
#[tokio::test(start_paused = true)]
async fn two_sound_tracks_spectrograms_land_on_lanes_of_their_own_and_a_rerun_touches_only_its_own() {
    let bench = Bench::new();
    let session = bench.served.session();
    let cx = Bench::person();
    let one = sound_named(&bench, "one.wav").await;
    let two = sound_named(&bench, "two.wav").await;
    assert_ne!(one, two, "two distinct sound tracks");
    let store = bench.commands.captures().store().clone();

    let first_job = session.analyses().start(&cx, one, Some(ResultLane(0)), SMALL.into()).await.expect("begun");
    assert_eq!(bench.ended(first_job).await, JobStateOwned::Done);
    let second_job = session.analyses().start(&cx, two, Some(ResultLane(0)), SMALL.into()).await.expect("begun");
    assert_eq!(bench.ended(second_job).await, JobStateOwned::Done);

    let listed = analysed(&session, &cx).await.spectrograms;
    assert_eq!(listed.len(), 2, "one lane per source");
    let first = listed.iter().find(|s| s.input == one).copied().expect("the first source's spectrogram");
    let second = listed.iter().find(|s| s.input == two).copied().expect("the second source's spectrogram");
    assert_ne!(first.output.track, second.output.track, "each source's own lane, not merged (AX-27)");
    assert!(shows(&store, first.output.run), "the first lane shows");
    assert!(shows(&store, second.output.run), "the second lane shows too, not hidden by the first");

    let wider = SpectrogramSettings { fft: Count::new(2048), overlap: Count::new(1024), ..SMALL };
    let rerun = session.analyses().start(&cx, one, Some(ResultLane(0)), wider.into()).await.expect("begun again");
    assert_eq!(bench.ended(rerun).await, JobStateOwned::Done);

    let listed = analysed(&session, &cx).await.spectrograms;
    assert_eq!(listed.len(), 2, "still one lane per source");
    let first_again = listed.iter().find(|s| s.input == one).copied().expect("the first source's spectrogram");
    let second_again = listed.iter().find(|s| s.input == two).copied().expect("the second source's spectrogram");
    assert_eq!((first_again.settings, first_again.job), (wider, Some(rerun)), "the first's rerun took");
    assert_eq!(second_again, second, "the second untouched by the first's rerun");
    assert!(discarded(&store, first.output.run), "the first's old run is gone");
    assert!(shows(&store, first_again.output.run), "the first's new run shows");
    assert!(shows(&store, second_again.output.run), "the second still shows, undisturbed");
}

#[tokio::test(start_paused = true)]
async fn a_saved_project_opens_with_its_spectrogram() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("ice.wwt");
    let cx = Bench::person();
    let saved = {
        let bench = Bench::on_files();
        let always = sw_settings::AnalysisKind {
            save: sw_settings::SaveData::Always,
            ..sw_settings::AnalysisSettings::default().spectrogram
        };
        bench
            .commands
            .use_analysis_settings(sw_settings::AnalysisSettings { spectrogram: always, ..Default::default() });
        let session = bench.served.session();
        let input = sound(&bench).await;
        let job = session.analyses().start(&cx, input, Some(ResultLane(0)), SMALL.into()).await.expect("begun");
        assert_eq!(bench.ended(job).await, JobStateOwned::Done);
        let saved = analysed(&session, &cx).await.spectrograms.first().copied().expect("one spectrogram");
        session.project().save_as(&cx, at(&file)).await.expect("saved");
        saved
    };
    assert!(saved.steps.get() > 0, "time steps written: {saved:?}");

    let bench = Bench::on_files();
    let session = bench.served.session();
    session.open(&cx, at(&file)).await.expect("opened");
    let listed = analysed(&session, &cx).await.spectrograms;
    let found = listed.first().copied().expect("the saved spectrogram");
    assert_eq!(found, sw_analyses_api::SpectrogramInfo { job: None, ..saved }, "the same, without its job");
    assert!(shows(bench.commands.captures().store(), found.output.run), "its lane shows");
    session
        .analyses()
        .drop(&cx, saved.input, AnalysisKind::Spectrogram, ResultLane(0))
        .await
        .expect("dropped");
    assert!(analysed(&session, &cx).await.spectrograms.is_empty(), "none left");
}

/// A spectrogram whose job still ran at the save is saved by its recipe and computed again on open, to the same steps.
#[tokio::test(start_paused = true)]
async fn a_spectrogram_computed_at_a_save_is_computed_again_on_open() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("ice.wwt");
    let cx = Bench::person();
    let whole = {
        let bench = Bench::on_files();
        let session = bench.served.session();
        let input = sound(&bench).await;
        let job = session.analyses().start(&cx, input, Some(ResultLane(0)), SMALL.into()).await.expect("begun");
        assert_eq!(bench.ended(job).await, JobStateOwned::Done);
        analysed(&session, &cx).await.spectrograms.first().copied().expect("one spectrogram")
    };
    let input = {
        let tasks = Arc::new(HeldTasks::new(sw_jobs::spectrogram::TASK, Arc::new(TokioTasks)));
        let bench = Bench::on_files_on(tasks.clone());
        let session = bench.served.session();
        let input = sound(&bench).await;
        let job = session.analyses().start(&cx, input, Some(ResultLane(0)), SMALL.into()).await.expect("begun");
        session.project().save_as(&cx, at(&file)).await.expect("saved");
        assert!(tasks.take().is_some(), "the job is held: it runs past the save");
        assert_eq!(session.jobs().one(&cx, job).await.expect("listed").state, JobStateOwned::Running);
        input
    };

    let bench = Bench::on_files();
    let session = bench.served.session();
    session.open(&cx, at(&file)).await.expect("opened");
    let listed = analysed(&session, &cx).await.spectrograms;
    let job = listed.first().and_then(|found| found.job).expect("computed again as a job");
    assert_eq!(bench.ended(job).await, JobStateOwned::Done);
    let found = analysed(&session, &cx).await.spectrograms.first().copied().expect("one");
    assert_eq!((found.input, found.settings), (input, SMALL), "the same recipe");
    assert_eq!(found.steps, whole.steps, "the same steps as computed whole");
    assert!(shows(bench.commands.captures().store(), found.output.run), "its lane shows");
}

/// A job stops at its next batch: cancelled, or replaced before it ran, which drops its run.
#[tokio::test(start_paused = true)]
async fn a_job_cancelled_or_replaced_before_it_runs_stops() {
    let bench = Bench::new();
    let session = bench.served.session();
    let cx = Bench::person();
    let input = sound(&bench).await;
    let store = bench.commands.captures().store().clone();

    let job = session.analyses().start(&cx, input, Some(ResultLane(0)), SMALL.into()).await.expect("begun");
    session.jobs().cancel(&cx, job).await.expect("cancelled");
    assert_eq!(bench.ended(job).await, JobStateOwned::Cancelled);
    assert_eq!(analysed(&session, &cx).await.spectrograms.len(), 1, "a cancelled spectrogram stays");

    let replaced = session.analyses().start(&cx, input, Some(ResultLane(0)), SMALL.into()).await.expect("begun");
    let replacing = session.analyses().start(&cx, input, Some(ResultLane(0)), SMALL.into()).await.expect("begun again");
    assert_eq!(bench.ended(replaced).await, JobStateOwned::Cancelled, "replaced while it waited");
    assert_eq!(bench.ended(replacing).await, JobStateOwned::Done);
    let shown: Vec<_> = store.snapshot().expect("a snapshot").layers.values().flatten().map(|layer| layer.run).collect();
    let listed = analysed(&session, &cx).await.spectrograms;
    let output = listed.first().map(|s| s.output).expect("the last one's track");
    assert!(shown.contains(&output.run), "the last one shows");
    assert_eq!(shown.iter().filter(|run| **run != input.run).count(), 1, "nothing else of the spectrograms shows");
    assert_eq!(refused(session.jobs().cancel(&cx, JobId(77)).await), Some(SessionError::UnknownJob));
}

/// Settings out of range, a tape the session doesn't hold and a track that is no series are refused.
#[tokio::test(start_paused = true)]
async fn bad_settings_tapes_and_tracks_are_refused() {
    let bench = Bench::new();
    let session = bench.served.session();
    let cx = Bench::person();
    let input = sound(&bench).await;
    for bad in [
        SpectrogramSettings { fft: Count::new(1000), ..SMALL },
        SpectrogramSettings { fft: Count::new(32), overlap: Count::new(0), ..SMALL },
        SpectrogramSettings { overlap: Count::new(1024), ..SMALL },
        SpectrogramSettings { channel: 1, ..SMALL },
    ] {
        let reply = session.analyses().start(&cx, input, Some(ResultLane(0)), bad.into()).await;
        assert!(matches!(reply, Err(CallError::Common(_))), "{bad:?}: {reply:?}");
    }
    let elsewhere = TrackRef { run: RunId { record: [9; 16], nonce: 9 }, ..input };
    let reply = session.analyses().start(&cx, elsewhere, Some(ResultLane(0)), SMALL.into()).await;
    assert_eq!(refused(reply), Some(SessionError::Lookup { lookup: LookupError::UnknownTape }));
    let no_track = TrackRef { track: sw_api_types::TrackId(0xdead), ..input };
    assert_eq!(
        refused(session.analyses().start(&cx, no_track, Some(ResultLane(0)), SMALL.into()).await),
        Some(SessionError::NotSeries)
    );
    let jobs = session.jobs().list(&cx).await.expect("the jobs");
    assert!(
        jobs.iter().all(|job| job.path.as_str() == "session.tapes.open_sound"),
        "nothing refused starts a job: {jobs:?}"
    );
}

/// Settings other than [SMALL]: twice the points, and Blackman-Harris.
const OTHER: SpectrogramSettings = SpectrogramSettings {
    fft: Count::new(2048),
    overlap: Count::new(1024),
    window: SpectrumWindow::BlackmanHarris,
    ..SMALL
};

/// The spectrogram of lane `lane` among `listed`.
fn lane_of(listed: &[SpectrogramInfo], lane: u32) -> SpectrogramInfo {
    listed.iter().find(|s| s.lane == ResultLane(lane)).copied().expect("the lane's spectrogram")
}

/// A sound takes the spectrogram again: each one a lane of its own with its own settings, side by side. A change of
/// one lane's settings and its Remove leave the other as it is.
#[tokio::test(start_paused = true)]
async fn a_sound_takes_a_spectrogram_again_as_a_lane_of_its_own() {
    let bench = Bench::new();
    let session = bench.served.session();
    let cx = Bench::person();
    let input = sound(&bench).await;
    let store = bench.commands.captures().store().clone();

    let first = session.analyses().start(&cx, input, None, SMALL.into()).await.expect("begun");
    assert_eq!(bench.ended(first).await, JobStateOwned::Done);
    let second = session.analyses().start(&cx, input, None, OTHER.into()).await.expect("begun beside it");
    assert_eq!(bench.ended(second).await, JobStateOwned::Done);
    let listed = analysed(&session, &cx).await.spectrograms;
    assert_eq!(listed.len(), 2, "two lanes: {listed:?}");
    let (one, two) = (lane_of(&listed, 0), lane_of(&listed, 1));
    assert_eq!((one.input, one.settings, one.job), (input, SMALL, Some(first)), "the first lane");
    assert_eq!((two.input, two.settings, two.job), (input, OTHER, Some(second)), "the second lane");
    assert_ne!(one.output.track, two.output.track, "a track each");
    assert!(shows(&store, one.output.run), "the first shows");
    assert!(shows(&store, two.output.run), "the second shows beside it");

    let hann = SpectrogramSettings { window: SpectrumWindow::Hann, ..OTHER };
    let rerun = session.analyses().start(&cx, input, Some(two.lane), hann.into()).await.expect("begun again");
    assert_eq!(bench.ended(rerun).await, JobStateOwned::Done);
    let listed = analysed(&session, &cx).await.spectrograms;
    assert_eq!(listed.len(), 2, "still two lanes");
    assert_eq!(lane_of(&listed, 0), one, "the first untouched");
    let again = lane_of(&listed, 1);
    assert_eq!((again.settings, again.job), (hann, Some(rerun)), "the second's new settings");
    assert_eq!(again.output.track, two.output.track, "on the same lane");
    assert!(discarded(&store, two.output.run), "the second's old run is gone");

    session.analyses().drop(&cx, input, AnalysisKind::Spectrogram, again.lane).await.expect("dropped");
    let listed = analysed(&session, &cx).await.spectrograms;
    assert_eq!(listed, vec![one], "the first alone is left");
    assert!(shows(&store, one.output.run), "and still shows");
    assert_eq!(
        refused(session.analyses().drop(&cx, input, AnalysisKind::Spectrogram, again.lane).await),
        Some(SessionError::NotFound)
    );
}

/// Two spectrograms of one sound with other settings, both listed again in a project opened from a save: `save` says
/// whether their data was saved or their recipes are computed again.
async fn two_kept_on_save_and_open(save: sw_settings::SaveData) {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("ice.wwt");
    let cx = Bench::person();
    let settings = sw_settings::AnalysisKind { save, ..sw_settings::AnalysisSettings::default().spectrogram };
    let analysis = sw_settings::AnalysisSettings { spectrogram: settings, ..Default::default() };
    let saved = {
        let bench = Bench::on_files();
        bench.commands.use_analysis_settings(analysis.clone());
        let session = bench.served.session();
        let input = sound(&bench).await;
        for settings in [SMALL, OTHER] {
            let job = session.analyses().start(&cx, input, None, settings.into()).await.expect("begun");
            assert_eq!(bench.ended(job).await, JobStateOwned::Done);
        }
        let saved = analysed(&session, &cx).await.spectrograms;
        session.project().save_as(&cx, at(&file)).await.expect("saved");
        saved
    };
    assert_eq!(saved.len(), 2, "two lanes saved: {saved:?}");

    let bench = Bench::on_files();
    bench.commands.use_analysis_settings(analysis);
    let session = bench.served.session();
    session.open(&cx, at(&file)).await.expect("opened");
    for job in analysed(&session, &cx).await.spectrograms.iter().filter_map(|s| s.job) {
        assert_eq!(bench.ended(job).await, JobStateOwned::Done, "computed again");
    }
    let listed = analysed(&session, &cx).await.spectrograms;
    assert_eq!(listed.len(), 2, "{save:?}: both lanes again: {listed:?}");
    for lane in [0, 1] {
        let (was, is) = (lane_of(&saved, lane), lane_of(&listed, lane));
        assert_eq!(
            (is.input, is.settings, is.output.track),
            (was.input, was.settings, was.output.track),
            "{save:?}: lane {lane}"
        );
        assert_eq!(is.steps, was.steps, "{save:?}: lane {lane}'s steps");
        assert!(shows(bench.commands.captures().store(), is.output.run), "{save:?}: lane {lane} shows");
    }
}

#[tokio::test(start_paused = true)]
async fn two_spectrograms_of_one_sound_are_both_saved_and_opened() {
    two_kept_on_save_and_open(sw_settings::SaveData::Always).await;
}

#[tokio::test(start_paused = true)]
async fn two_spectrograms_of_one_sound_are_computed_again_from_their_recipes_on_open() {
    two_kept_on_save_and_open(sw_settings::SaveData::Never).await;
}
