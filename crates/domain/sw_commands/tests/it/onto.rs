//! A sound file placed onto the track of an earlier one (FILE-4): at a time, after its end, or at the time the file
//! says it was made; the runs lie as layers of one track, and a placed run can be taken back.

use crate::Bench;
use crate::files::sound;
use crate::session::refused;
use crate::sound::{clip, path};
use sw_api::Scopewright as _;
use sw_api_types::{RunId, SessionTime, TapeRun, TrackId, TrackRef};
use sw_capture_api::{Capture as _, TrackFilterOwned};
use sw_session_api::{FileOpened, FileTimeSource, OntoStart, Session as _, SessionError, Spill, Tapes as _};
use sw_sound::{SoundRead as _, SoundStream as _, Stored, TrackSound};
use sw_sound_testkit::Clip;
use ww_si::Nanos;

/// The sound track of `run`.
fn track_of(bench: &Bench, run: RunId) -> TrackRef {
    let captures = bench.commands.captures();
    let (track, _) = sw_sound::sound_track(captures.store(), run).expect("readable").expect("a sound track");
    TrackRef { run, track }
}

/// Places the sound `file` onto `track` from `start` and lets it be read.
async fn onto(bench: &Bench, file: &str, track: TrackRef, start: OntoStart) -> TapeRun {
    let reply = bench
        .served
        .session()
        .tapes()
        .open_file_onto(&Bench::person(), path(file), track, start, Spill::Ask)
        .await;
    let FileOpened::Sound(opened) = reply.expect("placed") else {
        panic!("a sound, read at once")
    };
    bench.read(opened).await
}

/// The runs `track` shows, oldest first.
fn layers(bench: &Bench, track: TrackId) -> Vec<RunId> {
    let snap = bench.commands.captures().store().snapshot().expect("a snapshot");
    snap.layers(track).iter().map(|layer| layer.run).collect()
}

/// Where run `run` starts and ends, as the tapes list it.
async fn span(bench: &Bench, run: RunId) -> (SessionTime, Option<SessionTime>) {
    let tapes = bench.served.session().tapes().list(&Bench::person()).await.expect("the tapes");
    let listed = tapes.iter().flat_map(|tape| tape.runs.iter()).find(|listed| listed.run == run).expect("listed");
    (listed.start, listed.end)
}

/// A file placed at a time joins the earlier file's tape and track, both runs shown as its layers.
#[tokio::test(start_paused = true)]
async fn a_file_placed_at_a_time_lies_on_the_earlier_files_track() {
    let bench = Bench::new();
    let first = bench.root.path().join("first.wav");
    let second = bench.root.path().join("second.wav");
    clip(&first);
    clip(&second);
    let at = sound(&bench, first.to_str().expect("text"), Some(SessionTime::new(Nanos::new(0)))).await;
    let track = track_of(&bench, at.run);
    let later = SessionTime::new(Nanos::new(1_000_000_000));
    let placed = onto(&bench, second.to_str().expect("text"), track, OntoStart::At(later)).await;
    assert_eq!(placed.tape, at.tape, "the earlier file's tape");
    assert_eq!(span(&bench, placed.run).await.0, later, "at the time asked");
    assert_eq!(track_of(&bench, placed.run).track, track.track, "on the same track");
    assert_eq!(layers(&bench, track.track), vec![at.run, placed.run], "both shown, the placed one on top");
    let filter = TrackFilterOwned { tape: None, source: None, name: None };
    let page = bench.served.capture().tracks(&Bench::person(), filter, None, 10).await.expect("the tracks");
    let names: Vec<_> = page.tracks.iter().map(|info| info.name.as_str()).collect();
    assert!(names.contains(&"Sound second.wav"), "the placed run's track is named by its own file: {names:?}");
}

/// Appended, a file starts where the last run on the track ends; again, after that one.
#[tokio::test(start_paused = true)]
async fn an_appended_file_starts_where_the_track_ends() {
    let bench = Bench::new();
    let file = bench.root.path().join("take.wav");
    clip(&file);
    let file = file.to_str().expect("text");
    let at = sound(&bench, file, Some(SessionTime::new(Nanos::new(2_000_000_000)))).await;
    let track = track_of(&bench, at.run);
    let second = onto(&bench, file, track, OntoStart::Append).await;
    let end = span(&bench, at.run).await.1.expect("closed");
    assert_eq!(span(&bench, second.run).await.0, end, "right after the first");
    let third = onto(&bench, file, track, OntoStart::Append).await;
    let end = span(&bench, second.run).await.1.expect("closed");
    assert_eq!(span(&bench, third.run).await.0, end, "right after the second");
}

/// A WAV whose LIST INFO says when it was made is placed at that time, and `file_time` says so and from where.
#[tokio::test(start_paused = true)]
async fn a_wav_with_a_date_is_placed_at_it() {
    let bench = Bench::new();
    let first = bench.root.path().join("first.wav");
    clip(&first);
    let dated = bench.root.path().join("dated.wav");
    let samples: Vec<i64> = (0..1920).map(|k| k * 8).collect();
    Clip { rate: 192_000, bytes: 2 }
        .wav_created(&dated, &samples, "2026-12-17T09:30:00")
        .expect("written");
    let dated = dated.to_str().expect("text");
    let at = sound(&bench, first.to_str().expect("text"), None).await;
    // The bench's session starts 2026-12-17 00:00 UTC.
    let made = SessionTime::new(Nanos::new((9 * 3600 + 30 * 60) * 1_000_000_000));
    let said = bench.served.session().tapes().file_time(&Bench::person(), path(dated)).await.expect("a time");
    assert_eq!((said.at, said.source), (made, FileTimeSource::ListInfo), "09:30 from LIST INFO");
    let placed = onto(&bench, dated, track_of(&bench, at.run), OntoStart::FileTime).await;
    assert_eq!(span(&bench, placed.run).await.0, made, "placed at the time the file says");
}

/// A track that is not a file's sound, and a file that is not a sound, are refused.
#[tokio::test(start_paused = true)]
async fn only_a_sound_goes_onto_a_files_sound_track() {
    let bench = Bench::new();
    let session = bench.served.session();
    let cx = Bench::person();
    let file = bench.root.path().join("take.wav");
    clip(&file);
    let file = file.to_str().expect("text");
    let at = sound(&bench, file, None).await;
    let track = track_of(&bench, at.run);
    let wrong = TrackRef { run: at.run, track: TrackId(0xdead) };
    let reply = session.tapes().open_file_onto(&cx, path(file), wrong, OntoStart::Append, Spill::Ask).await;
    assert_eq!(refused(reply), Some(SessionError::NotSound), "another track");
    let notes = bench.root.path().join("notes.txt");
    std::fs::write(&notes, "x").expect("written");
    let reply = session
        .tapes()
        .open_file_onto(&cx, path(notes.to_str().expect("text")), track, OntoStart::Append, Spill::Ask)
        .await;
    assert_eq!(refused(reply), Some(SessionError::NotOpenable), "not a sound");
}

/// A placed run is taken back, which shows the earlier file alone again; a run not of a file is refused.
#[tokio::test(start_paused = true)]
async fn a_placed_run_is_taken_back() {
    let bench = Bench::new();
    let session = bench.served.session();
    let cx = Bench::person();
    let file = bench.root.path().join("take.wav");
    clip(&file);
    let file = file.to_str().expect("text");
    let at = sound(&bench, file, None).await;
    let track = track_of(&bench, at.run);
    let placed = onto(&bench, file, track, OntoStart::Append).await;
    session.tapes().remove_file_run(&cx, placed.run).await.expect("removed");
    assert_eq!(layers(&bench, track.track), vec![at.run], "the earlier file alone");
    let tapes = session.tapes().list(&cx).await.expect("the tapes");
    assert!(tapes.iter().flat_map(|tape| tape.runs.iter()).all(|run| run.run != placed.run), "no longer listed");
    let reply = session.tapes().remove_file_run(&cx, RunId { record: [5; 16], nonce: 9 }).await;
    assert_eq!(refused(reply), Some(SessionError::NotFileRun));
}

/// The tracks a file can be placed onto (FILE-5): each sound track once, however many runs lie on it, with its end;
/// one of another channel count says why it refuses the file; a file of no track's kind is refused.
#[tokio::test(start_paused = true)]
async fn onto_tracks_lists_each_sound_track_once_with_why_it_refuses() {
    let bench = Bench::new();
    let session = bench.served.session();
    let cx = Bench::person();
    let (first, second, stereo) = (
        bench.root.path().join("first.wav"),
        bench.root.path().join("second.wav"),
        bench.root.path().join("stereo.wav"),
    );
    clip(&first);
    clip(&second);
    let frames: Vec<i64> = (0..3840).collect();
    Clip { rate: 192_000, bytes: 2 }.wav_channels(&stereo, 2, &frames).expect("written");
    let (first, second, stereo) = (first.to_str().expect("text"), second.to_str().expect("text"), stereo.to_str().expect("text"));
    let none = session.tapes().onto_tracks(&cx, path(first)).await.expect("the tracks");
    assert!(none.is_empty(), "no sound track yet: {none:?}");
    let at = sound(&bench, first, Some(SessionTime::new(Nanos::new(0)))).await;
    let track = track_of(&bench, at.run);
    let placed = onto(&bench, second, track, OntoStart::Append).await;
    let listed = session.tapes().onto_tracks(&cx, path(second)).await.expect("the tracks");
    let [one] = listed.as_slice() else {
        panic!("one track, two runs on it: {listed:?}")
    };
    assert_eq!((one.track, one.name.as_str(), one.refused), (track, "first.wav", None));
    assert_eq!(Some(one.end), span(&bench, placed.run).await.1, "where the last run on it ends");
    let listed = session.tapes().onto_tracks(&cx, path(stereo)).await.expect("the tracks");
    let refused_there = listed.first().and_then(|track| track.refused);
    assert_eq!(refused_there, Some(SessionError::OtherChannels { track: 1, file: 2 }), "{listed:?}");
    let notes = bench.root.path().join("notes.txt");
    std::fs::write(&notes, "x").expect("written");
    let reply = session.tapes().onto_tracks(&cx, path(notes.to_str().expect("text"))).await;
    assert_eq!(refused(reply), Some(SessionError::NotOpenable), "no track holds a text file");
}

/// Every sample of the sound track `track` over its own span, at its own shape.
fn samples_of(bench: &Bench, track: TrackRef) -> (Stored, Vec<f32>) {
    let store = std::sync::Arc::clone(bench.commands.captures().store());
    let mut sound = TrackSound::open(store, track.run, track.track).expect("a sound");
    let stored = sound.stored();
    let mut stream = sound.sound(sound.span(), sound.info().shape()).expect("a stream");
    let mut out = Vec::new();
    let mut buf = vec![0.0; 4096];
    loop {
        let n = stream.read(&mut buf).expect("a read");
        if n == 0 {
            return (stored, out);
        }
        out.extend_from_slice(buf.get(..n).expect("n fits"));
    }
}

/// A 24-bit file appended onto the track of a 16-bit one is stored as 16-bit, its values kept to 16 bits: the store
/// shows both runs, none as missing for samples of another shape.
#[tokio::test(start_paused = true)]
async fn a_file_of_another_sample_type_is_stored_as_its_track_stores() {
    let bench = Bench::new();
    let (first, second) = (bench.root.path().join("first.wav"), bench.root.path().join("second.wav"));
    let quarter: Vec<i64> = vec![8_192; 9_600];
    let half: Vec<i64> = vec![4_194_304; 9_600];
    Clip { rate: 192_000, bytes: 2 }.wav(&first, &quarter).expect("written");
    Clip { rate: 192_000, bytes: 3 }.wav(&second, &half).expect("written");
    let at = sound(&bench, first.to_str().expect("text"), Some(SessionTime::new(Nanos::new(0)))).await;
    let track = track_of(&bench, at.run);
    let placed = onto(&bench, second.to_str().expect("text"), track, OntoStart::Append).await;

    let (stored, values) = samples_of(&bench, track_of(&bench, placed.run));
    assert_eq!(stored, Stored::I16, "as the track stores");
    assert_eq!(values.len(), 9_600, "every sample");
    assert!(values.iter().all(|v| (v - 0.5).abs() < 1e-4), "half of full scale: {:?}", values.first());
    let timeline = bench.commands.captures().store().timeline().expect("a timeline");
    let holes = timeline.track(track.track).expect("the track").holes(None);
    assert!(holes.is_empty(), "no run shows as missing: {holes:?}");
    assert_eq!(layers(&bench, track.track), vec![at.run, placed.run], "both shown");
}
