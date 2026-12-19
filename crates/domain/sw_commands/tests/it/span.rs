//! A span analysis (TL-255): a lane over a span of session time alone, its parts over the runs the span covers, each
//! read and shown over that span. It keeps its span through new settings and through a project saved and opened
//! again, by its data or by its recipe.

use crate::analyses::analysed;
use crate::files::sound;
use crate::lanes::{clock_of, done, layers, onto, saw, track_of};
use crate::project::at;
use crate::session::refused;
use crate::spectrogram::SMALL;
use crate::{Bench, TokioTasks};
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_api_types::{SessionTime, TimeRange, TrackRef};
use sw_commands::HeldTasks;
use sw_session_api::{Analyses as _, JobStateOwned, Jobs as _, Project as _, ResultLane, Session as _, SessionError, SpectrogramSettings};
use sw_settings::{AnalysisKind, AnalysisSettings, SaveData};
use ww_si::{Count, Nanos};

/// A millisecond, on the session's clock.
fn ms(ms: i64) -> SessionTime {
    SessionTime::new(Nanos::new(ms * 1_000_000))
}

/// 10 ms to 30 ms of the session: inside the first file, which lasts 50 ms from 0.
fn inside() -> TimeRange {
    TimeRange::new(ms(10), ms(30)).expect("a range")
}

/// A sawtooth file at 0 s on a track, and a second one placed onto it at 1 s; the track.
async fn two_files(bench: &Bench) -> TrackRef {
    let first = sound(bench, &saw(bench, "first.wav"), Some(ms(0))).await;
    let track = track_of(bench, first.run);
    onto(bench, &saw(bench, "second.wav"), track, ms(1000)).await;
    track
}

/// The ticks of the first file's clock `span` lies over, as its lane shows them.
fn own_ticks(bench: &Bench, track: TrackRef, span: TimeRange) -> (i64, i64) {
    let place = bench.commands.captures().place_of(track.run).expect("readable").expect("placed");
    (span.start.raw() - place.shift.0, span.end.raw() - place.shift.0)
}

#[tokio::test(start_paused = true)]
async fn a_span_spectrogram_covers_only_its_span() {
    let bench = Bench::new();
    let session = bench.served.session();
    let cx = Bench::person();
    let track = two_files(&bench).await;
    let whole = session.analyses().start(&cx, track, None, SMALL.into()).await.expect("begun whole");
    done(&bench, analysed(&session, &cx).await.spectrograms.iter().map(|part| part.job)).await;
    let span = session
        .analyses()
        .start_span(&cx, track, inside(), SMALL.into())
        .await
        .expect("begun over the span");
    assert_ne!(span, whole, "a job of its own");
    done(&bench, [Some(span)]).await;

    let listed = analysed(&session, &cx).await.spectrograms;
    let whole: Vec<_> = listed.iter().filter(|part| part.span.is_none()).collect();
    let over: Vec<_> = listed.iter().filter(|part| part.span == Some(inside())).collect();
    assert_eq!((whole.len(), over.len()), (2, 1), "a whole part per file, one span part: {listed:?}");
    let (whole, over) = (whole.iter().find(|part| part.input == track).expect("the first file's"), over[0]);
    assert_eq!((over.input, over.lane, over.job), (track, ResultLane(1), Some(span)), "{over:?}");
    assert!(0 < over.steps.get() && over.steps < whole.steps, "fewer steps than the file: {over:?} {whole:?}");
    let shown = layers(&bench, over.output.track);
    let (start, end) = own_ticks(&bench, track, inside());
    let clock = clock_of(&bench, track.run);
    assert_eq!(
        shown,
        vec![(over.output.run, Some((clock, start, end)))],
        "shown over the span alone, on the file's clock"
    );
}

#[tokio::test(start_paused = true)]
async fn a_span_over_no_file_is_refused_and_new_settings_keep_the_span() {
    let bench = Bench::new();
    let session = bench.served.session();
    let cx = Bench::person();
    let track = two_files(&bench).await;
    let gap = TimeRange::new(ms(200), ms(700)).expect("a range");
    let reply = session.analyses().start_span(&cx, track, gap, SMALL.into()).await;
    assert_eq!(refused(reply), Some(SessionError::WrongParams), "the gap between the files holds no run");

    let job = session.analyses().start_span(&cx, track, inside(), SMALL.into()).await.expect("begun");
    done(&bench, [Some(job)]).await;
    let wider = SpectrogramSettings { fft: Count::new(2048), overlap: Count::new(1024), ..SMALL };
    let rerun = session.analyses().start(&cx, track, Some(ResultLane(0)), wider.into()).await.expect("begun again");
    done(&bench, [Some(rerun)]).await;
    let listed = analysed(&session, &cx).await.spectrograms;
    let parts: Vec<_> = listed.iter().map(|part| (part.lane, part.settings, part.span)).collect();
    assert_eq!(parts, vec![(ResultLane(0), wider, Some(inside()))], "the lane keeps its span");
}

#[tokio::test(start_paused = true)]
async fn a_saved_span_spectrogram_opens_over_its_span() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("span.wwt");
    let cx = Bench::person();
    let saved = {
        let bench = Bench::on_files();
        let always = AnalysisKind {
            save: SaveData::Always,
            ..AnalysisSettings::default().spectrogram
        };
        bench.commands.use_analysis_settings(AnalysisSettings { spectrogram: always, ..Default::default() });
        let session = bench.served.session();
        let track = two_files(&bench).await;
        let job = session.analyses().start_span(&cx, track, inside(), SMALL.into()).await.expect("begun");
        assert_eq!(bench.ended(job).await, JobStateOwned::Done);
        let saved = analysed(&session, &cx).await.spectrograms.first().copied().expect("one part");
        session.project().save_as(&cx, at(&file)).await.expect("saved");
        saved
    };

    let bench = Bench::on_files();
    let session = bench.served.session();
    session.open(&cx, at(&file)).await.expect("opened");
    let listed = analysed(&session, &cx).await.spectrograms;
    assert_eq!(
        listed,
        vec![sw_session_api::SpectrogramInfo { job: None, ..saved }],
        "the same span, without its job"
    );
}

#[tokio::test(start_paused = true)]
async fn a_span_spectrogram_computed_at_a_save_is_computed_again_over_its_span() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("span.wwt");
    let cx = Bench::person();
    let whole = {
        let bench = Bench::on_files();
        let session = bench.served.session();
        let track = two_files(&bench).await;
        let job = session.analyses().start_span(&cx, track, inside(), SMALL.into()).await.expect("begun");
        assert_eq!(bench.ended(job).await, JobStateOwned::Done);
        analysed(&session, &cx).await.spectrograms.first().copied().expect("one part")
    };
    {
        let tasks = Arc::new(HeldTasks::new(sw_jobs::spectrogram::TASK, Arc::new(TokioTasks)));
        let bench = Bench::on_files_on(tasks.clone());
        let session = bench.served.session();
        let track = two_files(&bench).await;
        let job = session.analyses().start_span(&cx, track, inside(), SMALL.into()).await.expect("begun");
        session.project().save_as(&cx, at(&file)).await.expect("saved");
        assert!(tasks.take().is_some(), "the job is held: it runs past the save");
        assert_eq!(session.jobs().one(&cx, job).await.expect("listed").state, JobStateOwned::Running);
    }

    let bench = Bench::on_files();
    let session = bench.served.session();
    session.open(&cx, at(&file)).await.expect("opened");
    let job = analysed(&session, &cx)
        .await
        .spectrograms
        .first()
        .and_then(|part| part.job)
        .expect("computed again");
    assert_eq!(bench.ended(job).await, JobStateOwned::Done);
    let found = analysed(&session, &cx).await.spectrograms.first().copied().expect("one part");
    assert_eq!((found.span, found.settings, found.steps), (Some(inside()), SMALL, whole.steps), "the same recipe");
}
