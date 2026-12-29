//! A sound file placed onto the track of an earlier one (FILE-4): at a time, after its end, or at the time the file
//! says it was made; the runs lie as layers of one track, and a placed run can be taken back.

use crate::Bench;
use crate::files::sound;
use crate::session::refused;
use crate::sound::{clip, path};
use sw_api::Scopewright as _;
use sw_api_types::{RunId, SessionTime, TapeRun, TrackId, TrackRef};
use sw_capture_api::{Capture as _, TrackFilterOwned};
use sw_session_api::{FileOpened, FileTimeSource, OntoStart, RunDate, RunInfo, Session as _, SessionError, Spill, Tapes as _};
use sw_sound::{SoundRead as _, SoundStream as _, Stored, TrackSound};
use sw_sound_testkit::Clip;
use ww_si::Nanos;

/// The sound track of `run`.
pub(crate) fn track_of(bench: &Bench, run: RunId) -> TrackRef {
    let captures = bench.commands.captures();
    let (track, _) = sw_sound::sound_track(captures.store(), run).expect("readable").expect("a sound track");
    TrackRef { run, track }
}

/// Places the sound `file` onto `track` from `start` and lets it be read.
pub(crate) async fn onto(bench: &Bench, file: &str, track: TrackRef, start: OntoStart) -> TapeRun {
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
pub(crate) fn layers(bench: &Bench, track: TrackId) -> Vec<RunId> {
    let snap = bench.commands.captures().store().snapshot().expect("a snapshot");
    snap.layers(track).iter().map(|layer| layer.run).collect()
}

/// Where run `run` starts and ends, as the tapes list it.
async fn span(bench: &Bench, run: RunId) -> (SessionTime, Option<SessionTime>) {
    let listed = listed(bench, run).await;
    (listed.start, listed.end)
}

/// Run `run` as the bench's session lists it.
pub(crate) async fn listed(bench: &Bench, run: RunId) -> RunInfo {
    let tapes = bench.served.session().tapes().list(&Bench::person()).await.expect("the tapes");
    *tapes.iter().flat_map(|tape| tape.runs.iter()).find(|listed| listed.run == run).expect("listed")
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
    let told = page.tracks.iter().map(|info| (info.name.as_str(), info.file.as_ref().map(|file| file.as_str())));
    let told: Vec<_> = told.collect();
    assert_eq!(
        told,
        [("Sound", Some("first.wav")), ("Sound", Some("second.wav"))],
        "one lane, each run its own file"
    );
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
    let said = bench
        .served
        .session()
        .tapes()
        .file_time(&Bench::person(), path(dated))
        .await
        .expect("a time")
        .expect("a date");
    assert_eq!((said.at, said.source), (made, FileTimeSource::ListInfo), "09:30 from LIST INFO");
    let placed = onto(&bench, dated, track_of(&bench, at.run), OntoStart::FileTime).await;
    assert_eq!(span(&bench, placed.run).await.0, made, "placed at the time the file says");
    let dated = listed(&bench, placed.run).await.dated;
    assert_eq!(dated, Some(RunDate::File(FileTimeSource::ListInfo)), "dated by what the file says");
    assert_eq!(listed(&bench, at.run).await.dated, None, "a file opened now is undated");
}

/// A file whose only time is the zero of an unset clock holds no date: `file_time` says none, and a start at its file
/// time is refused with `Undated`, never placed at 1970.
#[tokio::test(start_paused = true)]
async fn a_file_at_a_clocks_zero_has_no_date_to_start_at() {
    let bench = Bench::new();
    let first = bench.root.path().join("first.wav");
    clip(&first);
    let undated = bench.root.path().join("undated.wav");
    clip(&undated);
    let file = std::fs::File::options().write(true).open(&undated).expect("opened");
    file.set_modified(std::time::UNIX_EPOCH).expect("its time is set");
    let undated = undated.to_str().expect("text");
    let at = sound(&bench, first.to_str().expect("text"), None).await;
    let said = bench.served.session().tapes().file_time(&Bench::person(), path(undated)).await.expect("an answer");
    assert_eq!(said, None, "no date");
    let reply = bench
        .served
        .session()
        .tapes()
        .open_file_onto(&Bench::person(), path(undated), track_of(&bench, at.run), OntoStart::FileTime, Spill::Ask)
        .await;
    assert_eq!(refused(reply), Some(SessionError::Undated));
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
    let mut sound = TrackSound::open(&bench.commands.captures(), track.run, track.track).expect("a sound");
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

/// Every value the sound track `track` stores, as `T`, exactly as the store holds it.
fn stored_values<T: ww_tape::Sample>(bench: &Bench, track: TrackRef) -> Vec<T> {
    let held = bench.commands.captures().store().read_run(track.run).expect("held");
    let chain = held.streams.get(&track.track).unwrap_or(&held.events);
    let read = chain.samples::<T>(track.track, None).expect("read");
    read.runs.into_iter().flat_map(|run| run.values).collect()
}

/// Opens `first` from time 0, then appends `second` onto its track: the track, the run of `first` and the run placed.
async fn placed_after(bench: &Bench, (first, second): (&std::path::Path, &std::path::Path)) -> (TrackRef, RunId, RunId) {
    let at = sound(bench, first.to_str().expect("text"), Some(SessionTime::new(Nanos::new(0)))).await;
    let track = track_of(bench, at.run);
    let placed = onto(bench, second.to_str().expect("text"), track, OntoStart::Append).await;
    (track, at.run, placed.run)
}

/// The track `track` shows no run as missing.
fn no_holes(bench: &Bench, track: TrackId) {
    let timeline = bench.commands.captures().store().timeline().expect("a timeline");
    let holes = timeline.track(track).expect("the track").holes(None);
    assert!(holes.is_empty(), "no run shows as missing: {holes:?}");
}

/// A 32-bit file appended onto the track of a 16-bit one widens the track to 32 bits (FILE-10): the file keeps every
/// bit, and the earlier run, written anew in its place, reads the same values.
#[tokio::test(start_paused = true)]
async fn a_wider_file_widens_its_track_and_every_sample_stays_exact() {
    let bench = Bench::new();
    let (first, second) = (bench.root.path().join("first.wav"), bench.root.path().join("second.wav"));
    let narrow: Vec<i64> = (0..9_600).map(|i| if i % 2 == 0 { 8_191 } else { -12_345 }).collect();
    let wide: Vec<i64> = (0..9_600).map(|i| if i % 2 == 0 { 0x0123_4567 } else { -0x7654_3211 }).collect();
    Clip { rate: 192_000, bytes: 2 }.wav(&first, &narrow).expect("written");
    Clip { rate: 192_000, bytes: 4 }.wav(&second, &wide).expect("written");
    let at = sound(&bench, first.to_str().expect("text"), Some(SessionTime::new(Nanos::new(0)))).await;
    let track = track_of(&bench, at.run);
    let (_, before) = samples_of(&bench, track);
    let placed = onto(&bench, second.to_str().expect("text"), track, OntoStart::Append).await.run;

    let shown = layers(&bench, track.track);
    let [copy, last] = shown.as_slice() else {
        panic!("two runs shown: {shown:?}")
    };
    assert_eq!(*last, placed, "the placed run on top");
    assert_ne!(*copy, at.run, "the earlier run written anew");
    let copy = TrackRef { run: *copy, track: track.track };
    let (stored, after) = samples_of(&bench, copy);
    assert_eq!(stored, Stored::I32, "the track widened to 32 bits");
    assert_eq!(after, before, "the earlier run reads the same values");
    let shifted: Vec<i32> = narrow.iter().map(|v| i32::try_from(v << 16).expect("fits")).collect();
    assert_eq!(stored_values::<i32>(&bench, copy), shifted, "each earlier sample widened exactly");
    let file: Vec<i32> = wide.iter().map(|v| i32::try_from(*v).expect("fits")).collect();
    assert_eq!(stored_values::<i32>(&bench, track_of(&bench, placed)), file, "every bit of the file");
    let tapes = bench.served.session().tapes().list(&Bench::person()).await.expect("readable").into_inner();
    let runs: Vec<RunId> = tapes.iter().flat_map(|tape| tape.runs.iter().map(|run| run.run)).collect();
    assert_eq!(runs, [copy.run, placed], "the copy in the earlier run's place");
    no_holes(&bench, track.track);
}

/// A 32-bit file appended onto a 16-bit track of two runs, the second placed over a span of it, writes both anew
/// (FILE-10): each copy shows as its run did, over the same span, and reads the same values.
#[tokio::test(start_paused = true)]
async fn each_earlier_run_is_written_anew_over_its_own_span() {
    let bench = Bench::new();
    let files = ["first.wav", "second.wav", "third.wav"].map(|name| bench.root.path().join(name));
    let [first, second, third] = &files;
    Clip { rate: 192_000, bytes: 2 }.wav(first, &[8_191; 9_600]).expect("written");
    Clip { rate: 192_000, bytes: 2 }.wav(second, &[-12_345; 9_600]).expect("written");
    Clip { rate: 192_000, bytes: 4 }.wav(third, &[0x0123_4567; 9_600]).expect("written");
    let (track, _, _) = placed_after(&bench, (first, second)).await;
    let ranges = |bench: &Bench| {
        let snap = bench.commands.captures().store().snapshot().expect("a snapshot");
        snap.layers(track.track)
            .iter()
            .map(|layer| (layer.run, layer.range.map(|range| range.span)))
            .collect::<Vec<_>>()
    };
    let before = ranges(&bench);
    let values: Vec<_> = before
        .iter()
        .map(|(run, _)| samples_of(&bench, TrackRef { run: *run, track: track.track }).1)
        .collect();
    let mut spans = Vec::new();
    for (run, _) in &before {
        spans.push(span(&bench, *run).await);
    }
    onto(&bench, third.to_str().expect("text"), track, OntoStart::Append).await;

    let after = ranges(&bench);
    assert_eq!(after.len(), 3, "two copies and the new run: {after:?}");
    for (((old, range), (copy, copied)), (values, spanned)) in before.iter().zip(&after).zip(values.iter().zip(&spans)) {
        assert_ne!(copy, old, "written anew");
        assert_eq!(copied, range, "over the same span of the track");
        let (stored, read) = samples_of(&bench, TrackRef { run: *copy, track: track.track });
        assert_eq!((stored, &read), (Stored::I32, values), "the same values, 32 bits wide");
        assert_eq!(span(&bench, *copy).await, *spanned, "the same span on its tape");
    }
    assert!(before.get(1).is_some_and(|(_, range)| range.is_some()), "the second run shows over a span");
    no_holes(&bench, track.track);
}

/// A 32-bit float file appended onto the track of a 32-bit integer one widens the track to 64-bit floats (FILE-10),
/// which hold every sample of both exactly.
#[tokio::test(start_paused = true)]
async fn a_float_file_onto_a_32_bit_track_widens_it_to_64_bit_floats() {
    let bench = Bench::new();
    let (first, second) = (bench.root.path().join("first.wav"), bench.root.path().join("second.wav"));
    let ints: Vec<i64> = (0..4_800).map(|i| if i % 2 == 0 { 0x0123_4567 } else { -0x7654_3211 }).collect();
    let floats: Vec<f32> = (0..4_800).map(|i| if i % 2 == 0 { 0.333_333_34 } else { -0.123_456_79 }).collect();
    Clip { rate: 48_000, bytes: 4 }.wav(&first, &ints).expect("written");
    sw_sound_testkit::float_wav(&second, 48_000, &floats).expect("written");
    let (track, earlier, placed) = placed_after(&bench, (&first, &second)).await;

    let shown = layers(&bench, track.track);
    let [copy, _] = shown.as_slice() else {
        panic!("two runs shown: {shown:?}")
    };
    assert_ne!(*copy, earlier, "the earlier run written anew");
    let copy = TrackRef { run: *copy, track: track.track };
    let exact: Vec<u64> = ints
        .iter()
        .map(|v| (f64::from(i32::try_from(*v).expect("fits")) / 2_147_483_648.0).to_bits())
        .collect();
    let copied: Vec<u64> = stored_values::<f64>(&bench, copy).iter().map(|v| v.to_bits()).collect();
    assert_eq!(copied, exact, "each earlier sample exact as a 64-bit float");
    let file: Vec<u64> = floats.iter().map(|v| f64::from(*v).to_bits()).collect();
    let read: Vec<u64> = stored_values::<f64>(&bench, track_of(&bench, placed)).iter().map(|v| v.to_bits()).collect();
    assert_eq!(read, file, "every bit of the file");
    assert_eq!(samples_of(&bench, copy).0, Stored::F64, "the track widened to 64-bit floats");
    no_holes(&bench, track.track);
}

/// A 16-bit file appended onto the track of a 32-bit one is stored as 32-bit, each sample widened exactly; the track
/// keeps its runs as they are.
#[tokio::test(start_paused = true)]
async fn a_narrower_file_is_widened_to_its_track() {
    let bench = Bench::new();
    let (first, second) = (bench.root.path().join("first.wav"), bench.root.path().join("second.wav"));
    let wide: Vec<i64> = vec![0x0123_4567; 4_800];
    let narrow: Vec<i64> = vec![-12_345; 4_800];
    Clip { rate: 48_000, bytes: 4 }.wav(&first, &wide).expect("written");
    Clip { rate: 48_000, bytes: 2 }.wav(&second, &narrow).expect("written");
    let (track, earlier, placed) = placed_after(&bench, (&first, &second)).await;

    assert_eq!(layers(&bench, track.track), vec![earlier, placed], "the earlier run kept");
    let placed = track_of(&bench, placed);
    assert_eq!(samples_of(&bench, placed).0, Stored::I32, "as the track stores");
    assert_eq!(stored_values::<i32>(&bench, placed), vec![-12_345 << 16; 4_800], "each sample widened exactly");
    no_holes(&bench, track.track);
}
