//! Sound files opened into the session through the gate (FILE-2): a run of tape 1 or a tape of their own, a track
//! that reads back as sound, and an agent's paths as far as the setting `agents.read_anywhere` reaches (AI-9).

use crate::Bench;
use crate::project::reach;
use crate::session::refused;
use std::path::Path;
use sw_analyses_api::{Analyses as _, BurstsSettings, ResultLane};
use sw_api::Scopewright as _;
use sw_api_types::SessionTime;
use sw_capture::eventfull_store::describe;
use sw_capture_api::{Capture as _, TrackFilterOwned, TrackKind};
use sw_items::sound::SampleFormat;
use sw_session_api::{
    FilePathOwned, JobStateOwned, Jobs as _, PROJECT_PATH_MAX, Project as _, RunKind, Session as _, SessionError, Tapes as _,
};
use sw_sound::{SoundRead as _, TrackSound};
use sw_sound_testkit::Clip;
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

/// Samples of the clip: 10 ms at 192 kHz.
const SAMPLES: u32 = 1920;

/// `path` as a file path.
pub(crate) fn path(path: &str) -> FilePathOwned {
    FilePathOwned(MaxLen::<String, PROJECT_PATH_MAX>::new(path.to_owned()).expect("a short path"))
}

/// A mono 16-bit WAV clip of [SAMPLES] at 192 kHz, at `file`: sample `k` is `8 k`.
pub(crate) fn clip(file: &Path) {
    let samples: Vec<i64> = (0..i64::from(SAMPLES)).map(|k| k * 8).collect();
    Clip { rate: 192_000, bytes: 2 }.wav(file, &samples).expect("the clip written");
}

#[tokio::test(start_paused = true)]
async fn a_sound_file_opens_as_a_run_of_tape_1_whose_track_reads_back() {
    let bench = Bench::new();
    let session = bench.served.session();
    let cx = Bench::person();
    let file = bench.root.path().join("ice.wav");
    clip(&file);
    let start = SessionTime::new(Nanos::new(2_000_000_000));
    let file = file.to_str().expect("a scratch path is text");
    let opened = session.tapes().open_sound(&cx, path(file), Some(start), false).await.expect("opened");
    assert!(!opened.offer_own_tape, "a small file is not offered a tape of its own");
    assert_eq!(opened.bytes.get(), u64::from(SAMPLES) * 2, "16-bit samples, two bytes each");
    let at = bench.read(opened).await;

    let tapes = session.tapes().list(&cx).await.expect("the tapes");
    let [listed] = tapes.as_slice() else {
        panic!("one tape: {tapes:?}")
    };
    assert_eq!((listed.tape, listed.name.as_str(), listed.gathers), (at.tape, "tape-1", true), "tape 1");
    let end = SessionTime::new(Nanos::new(2_010_000_000));
    let run = listed.runs.first().expect("the file's run");
    assert_eq!((run.run, run.kind, run.start, run.end), (at.run, RunKind::File, start, Some(end)), "10 ms");

    let store = bench.commands.captures().store().clone();
    let described = store.described(at.run).expect("the run is described");
    let def = described.tracks.values().find(|def| def.label == sw_sound::LABEL).expect("a sound track");
    let sound = TrackSound::open(&bench.commands.captures(), at.run, describe::track_def_id(def)).expect("the track reads as sound");
    assert_eq!(sound.info().rate.get(), 192_000, "at the file's rate");
    assert_eq!((sound.span().start().0, sound.span().end().0), (2_000_000_000, 2_010_000_000), "where the tape is");
    assert_eq!(crate::defined::undefined(&bench), [""; 0], "every type is defined in its run");
}

/// A sound file's run is shown over its track once closed, so the timeline keeps its lane; removing the tape takes
/// that back and hides the run.
#[tokio::test(start_paused = true)]
async fn a_sound_files_track_shows_until_its_tape_is_removed() {
    let bench = Bench::new();
    let session = bench.served.session();
    let cx = Bench::person();
    let file = bench.root.path().join("ice.wav");
    clip(&file);
    let file = file.to_str().expect("a scratch path is text");
    let opened = session.tapes().open_sound(&cx, path(file), None, false).await.expect("opened");
    let at = bench.read(opened).await;
    let store = bench.commands.captures().store().clone();
    let shows = |store: &sw_capture::eventfull_store::Store| {
        let snap = store.snapshot().expect("a snapshot");
        snap.layers.values().flatten().any(|layer| layer.run == at.run)
    };
    assert!(shows(&store), "the closed run shows over its track");

    session.tapes().remove(&cx, at.tape).await.expect("removed");
    assert!(!shows(&store), "no longer shown");
    let state = store.project().state();
    assert!(state.runs.get(&at.run).is_some_and(|run| run.hidden), "the run is hidden");
}

/// An agent finds a sound file's track through `capture.tracks` (FILE-2) and can run `find_bursts` on it (TL-15).
#[tokio::test(start_paused = true)]
async fn a_sound_files_track_is_found_through_capture_tracks_and_takes_bursts() {
    let bench = Bench::new();
    let session = bench.served.session();
    let cx = Bench::person();
    let file = bench.root.path().join("ice.wav");
    clip(&file);
    let file = file.to_str().expect("a scratch path is text");
    let opened = session.tapes().open_sound(&cx, path(file), None, false).await.expect("opened");
    let run = bench.read(opened).await.run;

    let capture = bench.served.capture();
    let filter = TrackFilterOwned { tape: None, source: None, name: None };
    let page = capture.tracks(&Bench::agent(), filter, None, 10).await.expect("the tracks are listed");
    let found = page.tracks.iter().find(|info| info.track.run == run).expect("the file's track is listed");
    assert_eq!(found.kind, TrackKind::Series, "a series of samples");
    let file = found.file.as_ref().map(|file| file.as_str());
    assert_eq!((found.name.as_str(), file), ("Sound", Some("ice.wav")), "as its lane, and its file");

    let job = session
        .analyses()
        .start(&cx, found.track, Some(ResultLane(0)), BurstsSettings::DEFAULT.into())
        .await
        .expect("begun");
    for _ in 0..100 {
        tokio::task::yield_now().await;
        let info = session.jobs().one(&cx, job).await.expect("the job is listed");
        if info.state != JobStateOwned::Running {
            assert_eq!(info.state, JobStateOwned::Done, "{info:?}");
            return;
        }
    }
    panic!("job {job:?} still runs");
}

#[tokio::test(start_paused = true)]
async fn a_file_that_is_no_sound_leaves_no_tape() {
    let bench = Bench::new();
    let session = bench.served.session();
    let cx = Bench::person();
    let notes = bench.root.path().join("notes.wav");
    std::fs::write(&notes, b"no sound in here").expect("written");
    let notes = notes.to_str().expect("text");
    assert_eq!(
        refused(session.tapes().open_sound(&cx, path(notes), None, false).await),
        Some(SessionError::NotSound)
    );
    let missing = bench.root.path().join("missing.wav");
    let missing = missing.to_str().expect("text");
    assert_eq!(
        refused(session.tapes().open_sound(&cx, path(missing), None, false).await),
        Some(SessionError::NotFound)
    );
    assert!(session.tapes().list(&cx).await.expect("the tapes").is_empty(), "no tape left behind");
}

#[tokio::test(start_paused = true)]
async fn an_agent_opens_a_sound_file_anywhere_by_default() {
    let bench = Bench::new();
    let session = bench.served.session();
    let agent = Bench::agent();
    let outside = bench.root.path().join("ice.wav");
    clip(&outside);
    let outside = outside.to_str().expect("text").to_owned();
    for path_out in [outside.as_str(), "../ice.wav"] {
        session.tapes().open_sound(&agent, path(path_out), None, false).await.expect(path_out);
    }
    assert!(!bench.root.path().join("sounds").exists(), "no sounds folder made for a read anywhere");
}

#[tokio::test(start_paused = true)]
async fn an_agents_sound_file_lies_in_the_sounds_folder_without_read_anywhere() {
    let bench = Bench::new();
    reach(&bench, (false, true));
    let session = bench.served.session();
    let agent = Bench::agent();
    let outside = bench.root.path().join("ice.wav");
    clip(&outside);
    let outside = outside.to_str().expect("text").to_owned();
    for path_out in [outside.as_str(), "../ice.wav"] {
        let reply = session.tapes().open_sound(&agent, path(path_out), None, false).await;
        assert_eq!(refused(reply), Some(SessionError::PathRefused), "{path_out}");
    }
    let sounds = bench.root.path().join("sounds");
    std::fs::create_dir_all(&sounds).expect("the sounds folder");
    clip(&sounds.join("ice.wav"));
    let opened = session
        .tapes()
        .open_sound(&agent, path("ice.wav"), None, false)
        .await
        .expect("inside the sounds folder");
    bench.read(opened).await;
}

/// What a sound file said of itself, its sample format, container, codec and tags among it, stays with its run, and a
/// saved project keeps it (FILE-6).
#[tokio::test(start_paused = true)]
async fn a_sound_files_run_keeps_what_the_file_said_across_save_and_reopen() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let project = kept.path().join("sound.wwt");
    let bench = Bench::on_files();
    let cx = Bench::person();
    let file = bench.root.path().join("ice.wav");
    let samples: Vec<i64> = (0..i64::from(SAMPLES)).map(|k| k * 8).collect();
    Clip { rate: 192_000, bytes: 2 }
        .wav_created(&file, &samples, "2026-12-18")
        .expect("the clip written");
    let file = file.to_str().expect("a scratch path is text");
    let opened = bench.served.session().tapes().open_sound(&cx, path(file), None, false).await.expect("opened");
    let at = bench.read(opened).await;
    let source = |bench: &Bench| {
        let described = bench.commands.captures().store().described(at.run).expect("the run is described");
        sw_sound::source_of(described.run.as_ref().expect("the run's record")).expect("the file's source")
    };
    let said = source(&bench);
    assert_eq!((said.rate.get(), said.channels.get()), (192_000, 1), "{said:?}");
    assert_eq!(said.format, SampleFormat::Int16, "{said:?}");
    assert_eq!(said.bits.map(|b| b.get()), Some(16), "{said:?}");
    assert_eq!(said.samples.map(|s| s.get()), Some(u64::from(SAMPLES)), "{said:?}");
    assert_eq!((said.container.as_str(), said.codec.as_str()), ("wave", "pcm_s16le"), "{said:?}");
    let tag = |name: &str| said.tags.iter().find(|t| t.name.as_str() == name).map(|t| t.value.as_str().to_owned());
    assert_eq!(tag("date").as_deref(), Some("2026-12-18"), "{said:?}");

    bench.served.session().project().save_as(&cx, crate::project::at(&project)).await.expect("saved");
    drop(bench);
    let bench = Bench::on_files_at([2; 16], crate::WALL_ZERO);
    bench.served.session().open(&cx, crate::project::at(&project)).await.expect("opened");
    assert_eq!(source(&bench), said, "the saved project keeps it");
}
