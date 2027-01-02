//! An analysis follows its lane (TL-244): it covers every run placed on its track, a file placed onto the track later
//! gets its own part over its own span while the parts before stay, and a file taken back takes its part along.

use crate::Bench;
use crate::analyses::analysed;
use crate::bursts::ended;
use crate::files::sound;
use crate::project::at;
use crate::sound::path;
use crate::spectrogram::SMALL;
use sw_analyses_api::{Analyses as _, BurstsSettings, ResultLane};
use sw_api::Scopewright as _;
use sw_api_types::eventfull_core::ClockSpan;
use sw_api_types::{RunId, SessionTime, TapeRun, TrackId, TrackRef};
use sw_capture::{Tick, TickSpan};
use sw_session_api::{FileOpened, JobId, JobStateOwned, OntoStart, Project as _, Session as _, Spill, Tapes as _};
use sw_settings::{AddedRun, AnalysisKind, AnalysisSettings};
use sw_sound_testkit::Clip;
use ww_si::{Micros, Nanos};

/// Samples a second of the clicks.
const RATE: u32 = 48_000;
/// Samples of the clicks: 1.2 s.
const SAMPLES: usize = 57_600;

/// A second, on the session's clock.
fn second(seconds: i64) -> SessionTime {
    SessionTime::new(Nanos::new(seconds * 1_000_000_000))
}

/// Writes a sawtooth of 50 ms at 192 kHz to `name` in the bench's folder; its path.
pub(crate) fn saw(bench: &Bench, name: &str) -> String {
    let file = bench.root.path().join(name);
    let samples: Vec<i64> = sw_sound_testkit::saw(16).take(9600).collect();
    Clip { rate: 192_000, bytes: 2 }.wav(&file, &samples).expect("the clip written");
    file.to_str().expect("text").to_owned()
}

/// Writes three clicks in a quiet noise, 1.2 s at 48 kHz, to `name` in the bench's folder; its path.
fn clicks(bench: &Bench, name: &str) -> String {
    let file = bench.root.path().join(name);
    let samples = sw_sound_testkit::clicks(16, SAMPLES, &[28_800, 38_400, 48_000], 96);
    Clip { rate: RATE, bytes: 2 }.wav(&file, &samples).expect("the clip written");
    file.to_str().expect("text").to_owned()
}

/// The sound track of `run`.
pub(crate) fn track_of(bench: &Bench, run: RunId) -> TrackRef {
    let captures = bench.commands.captures();
    let (track, _) = sw_sound::sound_track(captures.store(), run).expect("readable").expect("a sound track");
    TrackRef { run, track }
}

/// Places the sound `file` onto `track` at `start` and lets it be read.
pub(crate) async fn onto(bench: &Bench, file: &str, track: TrackRef, start: SessionTime) -> TapeRun {
    let session = bench.served.session();
    let reply = session
        .tapes()
        .open_file_onto(&Bench::person(), path(file), track, OntoStart::At(start), Spill::Ask)
        .await;
    let FileOpened::Sound(opened) = reply.expect("placed") else {
        panic!("a sound, read at once")
    };
    bench.read(opened).await
}

/// Lets every job in `jobs` run until it ends; each must be done.
pub(crate) async fn done(bench: &Bench, jobs: impl IntoIterator<Item = Option<JobId>>) {
    for job in jobs.into_iter().flatten() {
        assert_eq!(ended(bench, job).await, JobStateOwned::Done, "{job:?}");
    }
}

/// The runs shown over `track`, oldest first, and the spans they show over.
pub(crate) fn layers(bench: &Bench, track: TrackId) -> Vec<(RunId, Option<(u64, i64, i64)>)> {
    let snap = bench.commands.captures().store().snapshot().expect("a snapshot");
    let layers = snap.layers(track).iter();
    let range = |range: ClockSpan| (range.clock.0, range.span.start().0, range.span.end().0);
    layers.map(|layer| (layer.run, layer.range.map(range))).collect()
}

/// The key of the clock file run `run` counts on, which a copy of it counts on too (FILE-13).
pub(crate) fn clock_of(bench: &Bench, run: RunId) -> u64 {
    bench.commands.captures().file_clock(run.nonce).0
}

/// The analyses' settings with `kind` for each, a run added later computed or waiting as `added` says.
pub(crate) fn added(added: AddedRun) -> AnalysisSettings {
    let defaults = AnalysisSettings::default();
    AnalysisSettings {
        threads: defaults.threads,
        spectrogram: AnalysisKind { added, ..defaults.spectrogram },
        bursts: AnalysisKind { added, ..defaults.bursts },
        burst_groups: AnalysisKind { added, ..defaults.burst_groups },
        rate: AnalysisKind { added, ..defaults.rate },
        filter: AnalysisKind { added, ..defaults.filter },
        heat_map: AnalysisKind { added, ..defaults.heat_map },
        packets: AnalysisKind { added, ..defaults.packets },
        operator: AnalysisKind { added, ..defaults.operator },
        script: AnalysisKind { added, ..defaults.script },
    }
}

/// The process records the lane tests sweep: the ids of the runs hash them, so the parts' ids come in either order.
const RECORDS: core::ops::Range<u8> = 0..16;

/// A spectrogram covers every file on its lane: one placed later gets its own part over its own span, computed once,
/// and the first part is not computed again. The parts lie by where they are placed, whatever their runs' ids.
#[tokio::test(start_paused = true)]
async fn a_file_placed_onto_a_track_gets_its_own_spectrogram() {
    for record in RECORDS {
        a_file_gets_its_own_spectrogram([record; 16]).await;
    }
}

/// [a_file_placed_onto_a_track_gets_its_own_spectrogram] in a process of `record`.
async fn a_file_gets_its_own_spectrogram(record: [u8; 16]) {
    let bench = Bench::numbered(record);
    let session = bench.served.session();
    let cx = Bench::person();
    let first = sound(&bench, &saw(&bench, "first.wav"), Some(second(0))).await;
    let track = track_of(&bench, first.run);
    let job = session.analyses().start(&cx, track, Some(ResultLane(0)), SMALL.into()).await.expect("begun");
    done(&bench, [Some(job)]).await;
    let before = analysed(&session, &cx).await.spectrograms.first().copied().expect("one part");

    let placed = onto(&bench, &saw(&bench, "second.wav"), track, second(1)).await;
    let place = |run: RunId| bench.commands.captures().place_of(run).expect("described").expect("placed");
    let places = [place(first.run), place(placed.run)].map(|place| (place.clock.0, place.at.zero().0));
    let own = [(clock_of(&bench, first.run), 0), (clock_of(&bench, placed.run), 1_000_000_000)];
    assert_eq!(places, own, "each file stands on its own clock, where it was placed");
    let listed = analysed(&session, &cx).await.spectrograms;
    assert_eq!(listed.len(), 2, "a part per file: {listed:?}");
    done(&bench, listed.iter().map(|part| part.job)).await;
    let listed = analysed(&session, &cx).await.spectrograms;
    let kept = listed.iter().find(|part| part.input == track).expect("the first file's part");
    assert_eq!(*kept, before, "the first part is not computed again");
    let added = listed.iter().find(|part| part.input.run == placed.run).expect("the placed file's part");
    assert_eq!((added.input.track, added.settings), (track.track, SMALL), "the lane's settings");
    assert_eq!(added.output.track, before.output.track, "on the same result lane");
    assert!(added.steps.get() > 0, "computed: {added:?}");
    let shown = layers(&bench, before.output.track);
    assert_eq!(shown.len(), 2, "both parts show: {shown:?}");
    assert_eq!(
        shown.first().map(|layer| layer.0),
        Some(before.output.run),
        "the first part below, record {record:?}"
    );
    assert_eq!(
        shown.last().copied(),
        Some((added.output.run, Some((clock_of(&bench, placed.run), 0, 50_000_000)))),
        "over the placed file alone, on its clock, so it moves with the file"
    );

    session.tapes().remove_file_run(&cx, placed.run).await.expect("removed");
    let listed = analysed(&session, &cx).await.spectrograms;
    assert_eq!(listed.as_slice(), [before].as_slice(), "the placed file's part goes with it");
    assert_eq!(layers(&bench, before.output.track).len(), 1, "its run no longer shows");
}

/// Bursts cover every file on their lane the same: a file placed later is searched alone.
#[tokio::test(start_paused = true)]
async fn a_file_placed_onto_a_track_gets_its_own_bursts() {
    let bench = Bench::new();
    let session = bench.served.session();
    let cx = Bench::person();
    let first = sound(&bench, &clicks(&bench, "first.wav"), Some(second(0))).await;
    let track = track_of(&bench, first.run);
    let settings = BurstsSettings { gap: Micros::new(8_000), ..BurstsSettings::DEFAULT };
    let job = session.analyses().start(&cx, track, Some(ResultLane(0)), settings.into()).await.expect("begun");
    done(&bench, [Some(job)]).await;
    let before = analysed(&session, &cx).await.bursts.first().copied().expect("one part");
    assert_eq!(before.found.get(), 3, "three clicks: {before:?}");

    let placed = onto(&bench, &clicks(&bench, "second.wav"), track, second(2)).await;
    let listed = analysed(&session, &cx).await.bursts;
    done(&bench, listed.iter().map(|part| part.job)).await;
    let listed = analysed(&session, &cx).await.bursts;
    assert_eq!(listed.len(), 2, "a part per file: {listed:?}");
    let kept = listed.iter().find(|part| part.input == track).expect("the first file's part");
    assert_eq!(*kept, before, "the first part is not searched again");
    let added = listed.iter().find(|part| part.input.run == placed.run).expect("the placed file's part");
    assert_eq!((added.found.get(), added.settings, added.output.track), (3, settings, before.output.track));
    assert_eq!(layers(&bench, before.output.track).len(), 2, "both parts show on one lane");
}

/// A kind set to wait leaves a file placed later without a part until the lane's analysis is asked again with its
/// settings, which computes only the missing part.
#[tokio::test(start_paused = true)]
async fn an_added_file_waits_when_the_setting_says_so() {
    let bench = Bench::new();
    bench.commands.use_analysis_settings(added(AddedRun::Wait));
    let session = bench.served.session();
    let cx = Bench::person();
    let first = sound(&bench, &saw(&bench, "first.wav"), Some(second(0))).await;
    let track = track_of(&bench, first.run);
    let job = session.analyses().start(&cx, track, Some(ResultLane(0)), SMALL.into()).await.expect("begun");
    done(&bench, [Some(job)]).await;
    let before = analysed(&session, &cx).await.spectrograms.first().copied().expect("one part");

    let placed = onto(&bench, &saw(&bench, "second.wav"), track, second(1)).await;
    assert_eq!(analysed(&session, &cx).await.spectrograms.as_slice(), [before].as_slice(), "it waits");

    let job = session.analyses().start(&cx, track, Some(ResultLane(0)), SMALL.into()).await.expect("begun");
    done(&bench, [Some(job)]).await;
    let listed = analysed(&session, &cx).await.spectrograms;
    assert_eq!(listed.len(), 2, "{listed:?}");
    assert!(listed.contains(&before), "the first part stays as it was");
    let added = listed.iter().find(|part| part.input.run == placed.run).expect("the placed file's part");
    assert_eq!(added.job, Some(job), "the job computed the missing part");
}

/// A project saved with a file still waiting computes it on open once the setting computes added files: the recipe
/// names the lane.
#[tokio::test(start_paused = true)]
async fn an_opened_project_computes_what_its_lane_lacks() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("lane.wwt");
    let cx = Bench::person();
    let (track, placed) = {
        let bench = Bench::on_files();
        bench.commands.use_analysis_settings(added(AddedRun::Wait));
        let session = bench.served.session();
        let first = sound(&bench, &saw(&bench, "first.wav"), Some(second(0))).await;
        let track = track_of(&bench, first.run);
        let job = session.analyses().start(&cx, track, Some(ResultLane(0)), SMALL.into()).await.expect("begun");
        done(&bench, [Some(job)]).await;
        let placed = onto(&bench, &saw(&bench, "second.wav"), track, second(1)).await;
        assert_eq!(analysed(&session, &cx).await.spectrograms.len(), 1, "it waits");
        session.project().save_as(&cx, at(&file)).await.expect("saved");
        (track, placed)
    };

    let bench = Bench::on_files();
    let session = bench.served.session();
    session.open(&cx, at(&file)).await.expect("opened");
    let listed = analysed(&session, &cx).await.spectrograms;
    done(&bench, listed.iter().map(|part| part.job)).await;
    let listed = analysed(&session, &cx).await.spectrograms;
    let mut inputs: Vec<RunId> = listed.iter().map(|part| part.input.run).collect();
    inputs.sort_unstable();
    let mut wanted = vec![track.run, placed.run];
    wanted.sort_unstable();
    assert_eq!(inputs, wanted, "both files have their part: {listed:?}");
    assert!(listed.iter().all(|part| part.settings == SMALL && part.input.track == track.track));
}

/// A 16-bit file, its spectrogram, then a 24-bit file placed at the time it says, a second later: the gap between them
/// is a gap of the track, no silence, neither run shows as missing, and the spectrogram gets a part over each file:
/// over the first file as written anew at 32 bits (FILE-10).
#[tokio::test(start_paused = true)]
async fn files_of_two_sample_types_apart_each_get_a_spectrogram_and_a_gap_between() {
    let bench = Bench::new();
    let session = bench.served.session();
    let cx = Bench::person();
    let first = sound(&bench, &saw(&bench, "first.wav"), Some(second(0))).await;
    let track = track_of(&bench, first.run);
    let job = session.analyses().start(&cx, track, Some(ResultLane(0)), SMALL.into()).await.expect("begun");
    done(&bench, [Some(job)]).await;

    // The bench's session starts 2026-12-17 00:00 UTC: the file says it was made a second later.
    let dated = bench.root.path().join("dated.wav");
    let samples: Vec<i64> = sw_sound_testkit::saw(24).take(9_600).collect();
    Clip { rate: 192_000, bytes: 3 }
        .wav_created(&dated, &samples, "2026-12-17T00:00:01")
        .expect("written");
    let reply = session
        .tapes()
        .open_file_onto(&cx, path(dated.to_str().expect("text")), track, OntoStart::FileTime, Spill::Ask)
        .await;
    let FileOpened::Sound(opened) = reply.expect("placed") else {
        panic!("a sound, read at once")
    };
    let placed = bench.read(opened).await;
    let listed = analysed(&session, &cx).await.spectrograms;
    done(&bench, listed.iter().map(|part| part.job)).await;

    let timeline = bench.commands.captures().store().timeline().expect("a timeline");
    let lane = timeline.track(track.track).expect("the track");
    assert!(lane.holes(None).is_empty(), "no run shows as missing: {:?}", lane.holes(None));
    // The track counts on the clock of its newest file, the placed one, whose tick 0 stands a second after the first's.
    assert_eq!(lane.clock.map(|clock| clock.0), Some(clock_of(&bench, placed.run)));
    let covered = lane.coverage(TickSpan::new(Tick(-1_000_000_000), Tick(50_000_000)).expect("ordered"));
    let owners: Vec<_> = covered.iter().map(|covered| covered.owner.map(|owner| owner.run)).collect();
    let rewritten = timeline.layers(track.track).first().expect("a layer").run;
    assert_ne!(rewritten, first.run, "the first file written anew");
    assert_eq!(owners, vec![Some(rewritten), None, Some(placed.run)], "the first file, a gap, the second");
    let gap = covered.get(1).expect("the gap").span;
    // The first file's run reaches just past its last sample, a sample before 50 ms.
    assert!(gap.start() <= Tick(-950_000_000) && gap.end() == Tick(0), "{gap:?}");
    let listed = analysed(&session, &cx).await.spectrograms;
    assert_eq!(listed.len(), 2, "a part per file: {listed:?}");
    assert!(listed.iter().all(|part| part.steps.get() > 0), "each computed: {listed:?}");
    let mut inputs: Vec<RunId> = listed.iter().map(|part| part.input.run).collect();
    inputs.sort_unstable();
    let mut wanted = vec![rewritten, placed.run];
    wanted.sort_unstable();
    assert_eq!(inputs, wanted, "a part over the copy, none over the run it replaced");
    let output = listed.first().expect("a part").output.track;
    let shown: Vec<_> = layers(&bench, output).iter().map(|layer| layer.1).collect();
    let own = |run| Some((clock_of(&bench, run), 0, 50_000_000));
    let mut shown = shown;
    shown.sort_unstable();
    let mut wanted = vec![own(first.run), own(placed.run)];
    wanted.sort_unstable();
    assert_eq!(shown, wanted, "each over its file, on its clock: the copy counts on the first file's");
}
