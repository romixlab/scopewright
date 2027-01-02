//! File runs moved on the session's clock through the gate (FILE-13): each on a clock of its own, a move sets that
//! clock anew, so the samples read at the new place, a saved project opens with them there, and a spectrogram moves
//! along. A recording stands where it was made.

use crate::Bench;
use crate::project::at;
use crate::session::refused;
use crate::sound::{clip, path};
use crate::spectrogram::{SMALL, sound};
use sw_analyses_api::{Analyses as _, ResultLane};
use sw_api::Scopewright as _;
use sw_api_types::{RunId, SessionTime};
use sw_capture::eventfull_store::describe;
use sw_session_api::{JobStateOwned, Project as _, Session as _, SessionError, Tapes as _};
use sw_sound::{SoundRead as _, TrackSound};
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

/// `nanos` on the session's clock.
fn time(nanos: i64) -> SessionTime {
    SessionTime::new(Nanos::new(nanos))
}

/// Where run `run` of the bench's session starts and ends, as `session.tapes.list` lists it.
async fn span_of(bench: &Bench, run: RunId) -> (SessionTime, Option<SessionTime>) {
    let listed = bench.served.session().tapes().list(&Bench::person()).await.expect("the tapes");
    let found = listed
        .iter()
        .flat_map(|tape| tape.runs.iter())
        .find(|listed| listed.run == run)
        .expect("the run listed");
    (found.start, found.end)
}

/// The span of the sound track of `run` on the session's clock and its first samples, at full scale 1.
fn sound_of(bench: &Bench, run: RunId) -> ((i64, i64), Vec<f32>) {
    let captures = bench.commands.captures();
    let described = captures.store().described(run).expect("the run is described");
    let def = described.tracks.values().find(|def| def.label == sw_sound::LABEL).expect("a sound track");
    let mut sound = TrackSound::open(&captures, run, describe::track_def_id(def)).expect("the track reads as sound");
    let span = (sound.span().start().0, sound.span().end().0);
    let mut stream = sound.sound(sound.span(), sound.info().shape()).expect("a stream");
    let mut first = vec![0.0; 16];
    let read = sw_sound::SoundStream::read(&mut stream, &mut first).expect("a read");
    first.truncate(read);
    (span, first)
}

#[tokio::test(start_paused = true)]
async fn a_moved_file_reads_at_its_new_place_and_opens_there_saved() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let project = kept.path().join("moved.wwt");
    let cx = Bench::person();
    let (run, before) = {
        let bench = Bench::on_files();
        let session = bench.served.session();
        let file = bench.root.path().join("ice.wav");
        clip(&file);
        let file = file.to_str().expect("a scratch path is text");
        let opened = session.tapes().open_sound(&cx, path(file), Some(time(2_000_000_000)), false).await.expect("opened");
        let run = bench.read(opened).await.run;
        let (_, before) = sound_of(&bench, run);
        let runs = MaxLen::new(vec![run]).expect("one run");
        session.tapes().move_runs(&cx, runs, time(50_000_000_000)).await.expect("moved");
        let moved = (time(50_000_000_000), Some(time(50_010_000_000)));
        assert_eq!(span_of(&bench, run).await, moved, "listed at its new place, 10 ms long");
        let (span, after) = sound_of(&bench, run);
        assert_eq!(span, (50_000_000_000, 50_010_000_000), "its sound reads there");
        assert_eq!(after, before, "the same samples");
        session.project().save_as(&cx, at(&project)).await.expect("saved");
        (run, before)
    };
    let bench = Bench::on_files();
    let session = bench.served.session();
    session.open(&cx, at(&project)).await.expect("opened");
    let (start, _) = span_of(&bench, run).await;
    let (span, samples) = sound_of(&bench, run);
    assert_eq!((start.raw() - span.0, span.1 - span.0), (0, 10_000_000), "its sound where its run is listed");
    assert_eq!(samples, before, "the same samples");
}

#[tokio::test(start_paused = true)]
async fn a_spectrogram_moves_with_its_file() {
    let bench = Bench::new();
    let session = bench.served.session();
    let cx = Bench::person();
    let input = sound(&bench).await;
    let job = session.analyses().start(&cx, input, Some(ResultLane(0)), SMALL.into()).await.expect("begun");
    assert_eq!(bench.ended(job).await, JobStateOwned::Done);
    let output = crate::analyses::analysed(&session, &cx)
        .await
        .spectrograms
        .first()
        .copied()
        .expect("one spectrogram")
        .output;
    let shift = |run: RunId| bench.commands.captures().place_of(run).expect("placed").expect("on a clock").at.zero().0;
    let (start, _) = span_of(&bench, input.run).await;
    let apart = shift(output.run) - shift(input.run);

    let by = 7_000_000_000;
    let runs = MaxLen::new(vec![input.run]).expect("one run");
    session.tapes().move_runs(&cx, runs, time(start.raw() + by)).await.expect("moved");
    assert_eq!(shift(output.run) - shift(input.run), apart, "the spectrogram stays on its sound");
    let listed = crate::analyses::analysed(&session, &cx).await.spectrograms;
    assert_eq!(listed.first().map(|found| found.output), Some(output), "the same result, not computed again");
}

#[tokio::test(start_paused = true)]
async fn a_recording_or_an_unknown_run_is_refused() {
    let bench = Bench::new();
    let session = bench.served.session();
    let cx = Bench::person();
    let unknown = MaxLen::new(vec![RunId { record: [5; 16], nonce: 9 }]).expect("one run");
    let reply = session.tapes().move_runs(&cx, unknown, time(0)).await;
    assert_eq!(refused(reply), Some(SessionError::NotFileRun));
}
