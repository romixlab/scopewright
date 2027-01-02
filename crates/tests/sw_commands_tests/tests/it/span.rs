//! A span analysis (TL-255): a lane over a span of session time alone, its parts over the runs the span covers, each
//! read and shown over that span. It keeps its span through new settings and through a project saved and opened
//! again, by its data or by its recipe.

use crate::analyses::analysed;
use crate::files::sound;
use crate::lanes::{clock_of, done, layers, onto, saw, track_of};
use crate::project::{at, wrong_state};
use crate::session::refused;
use crate::spectrogram::SMALL;
use crate::{Bench, TokioTasks};
use std::sync::Arc;
use sw_analyses_api::{Analyses as _, ResultLane, SpectrogramSettings};
use sw_api::Scopewright as _;
use sw_api_types::{RunId, SelectionOwned, SessionTime, TimeRange, TrackId, TrackRef};
use sw_session_api::{JobStateOwned, Jobs as _, Project as _, Session as _, SessionError};
use sw_session_host::HeldTasks;
use sw_settings::{AnalysisKind, AnalysisSettings, SaveData};
use sw_view_api::View as _;
use ww_api::prelude::MaxLen;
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
    (span.start.raw() - place.at.zero().0, span.end.raw() - place.at.zero().0)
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
        vec![sw_analyses_api::SpectrogramInfo { job: None, ..saved }],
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

/// The runs each part of the session's one spectrogram lane reads, with the span each covers, and the lane's track.
async fn parts(bench: &Bench) -> (TrackId, Vec<(TrackRef, Option<TimeRange>)>) {
    let listed = analysed(&bench.served.session(), &Bench::person()).await.spectrograms;
    let output = listed.first().expect("a part").output.track;
    assert!(
        listed.iter().all(|part| (part.output.track, part.lane) == (output, ResultLane(0))),
        "one lane on one track: {listed:?}"
    );
    (output, listed.iter().map(|part| (part.input, part.span)).collect())
}

/// Lets every job of the session's spectrograms run until it ends.
async fn all_done(bench: &Bench) {
    let listed = analysed(&bench.served.session(), &Bench::person()).await.spectrograms;
    done(bench, listed.iter().map(|part| part.job)).await;
}

/// A lane over a span takes the whole track, on its own track with its settings, and its span again, which undoes that
/// (TL-361).
#[tokio::test(start_paused = true)]
async fn a_span_lane_takes_the_whole_track_and_its_span_back() {
    let bench = Bench::new();
    let session = bench.served.session();
    let cx = Bench::person();
    let track = two_files(&bench).await;
    session
        .analyses()
        .start_span(&cx, track, inside(), SMALL.into())
        .await
        .expect("begun over the span");
    all_done(&bench).await;
    let (output, before) = parts(&bench).await;
    assert_eq!(before, [(track, Some(inside()))]);
    let spans = |shown: Vec<(RunId, Option<(u64, i64, i64)>)>| shown.into_iter().map(|(_, range)| range).collect::<Vec<_>>();
    let shown = spans(layers(&bench, output));

    session.analyses().set_span(&cx, output, None).await.expect("begun over the whole track");
    all_done(&bench).await;
    let (now, whole) = parts(&bench).await;
    assert_eq!(now, output, "the lane keeps its track, and so its place, name and colours");
    assert_eq!(whole.len(), 2, "a part for each file: {whole:?}");
    assert!(whole.iter().all(|(_, span)| span.is_none()), "{whole:?}");
    assert_eq!(layers(&bench, output).len(), 2, "both show");
    let listed = analysed(&session, &cx).await.spectrograms;
    assert!(listed.iter().all(|part| part.settings == SMALL), "with the settings it had: {listed:?}");

    session.analyses().set_span(&cx, output, Some(inside())).await.expect("begun over the span again");
    all_done(&bench).await;
    assert_eq!(parts(&bench).await, (output, before), "as it was");
    assert_eq!(spans(layers(&bench, output)), shown, "shown over the span alone again");
}

/// What a lane showed stays until its new result shows, also the parts of files the new span leaves out (TL-361).
#[tokio::test(start_paused = true)]
async fn a_lane_shows_what_it_held_until_its_new_span_is_computed() {
    let tasks = Arc::new(HeldTasks::new(sw_jobs::spectrogram::TASK, Arc::new(TokioTasks)));
    let bench = Bench::on_files_on(tasks.clone());
    let session = bench.served.session();
    let cx = Bench::person();
    let track = two_files(&bench).await;
    session.analyses().start(&cx, track, None, SMALL.into()).await.expect("begun whole");
    while let Some(work) = tasks.take() {
        work.await;
    }
    all_done(&bench).await;
    let (output, _) = parts(&bench).await;
    let whole = layers(&bench, output);
    assert_eq!(whole.len(), 2, "a part for each file");

    session.analyses().set_span(&cx, output, Some(inside())).await.expect("begun over the span");
    assert_eq!(parts(&bench).await.1, [(track, Some(inside()))], "listed over its new span at once");
    assert_eq!(layers(&bench, output), whole, "both files' parts show while the new one is computed");
    while let Some(work) = tasks.take() {
        work.await;
    }
    all_done(&bench).await;
    let now = layers(&bench, output);
    let (start, end) = own_ticks(&bench, track, inside());
    let [(run, range)] = now[..] else {
        panic!("the new part alone: {now:?}")
    };
    assert_eq!(range, Some((clock_of(&bench, track.run), start, end)));
    assert!(whole.iter().all(|(old, _)| *old != run), "a new run");
}

/// A span the lane covers already, one over no file, and a track of no result are refused with the reason, and nothing
/// changes (TL-361).
#[tokio::test(start_paused = true)]
async fn a_span_a_lane_cannot_take_is_refused() {
    let bench = Bench::new();
    let session = bench.served.session();
    let cx = Bench::person();
    let track = two_files(&bench).await;
    session.analyses().start_span(&cx, track, inside(), SMALL.into()).await.expect("begun");
    all_done(&bench).await;
    let before = parts(&bench).await;
    let gap = TimeRange::new(ms(200), ms(700)).expect("a range");
    let reply = session.analyses().set_span(&cx, before.0, Some(gap)).await;
    assert_eq!(refused(reply), Some(SessionError::WrongParams), "the gap between the files holds no run");
    for (on, span) in [(before.0, Some(inside())), (track.track, None)] {
        let reply = session.analyses().set_span(&cx, on, span).await;
        assert!(wrong_state(&reply), "{on:?} over {span:?}: {reply:?}");
    }
    assert_eq!(parts(&bench).await, before, "nothing changed");
    session.analyses().set_span(&cx, before.0, None).await.expect("begun");
    all_done(&bench).await;
    let reply = session.analyses().set_span(&cx, before.0, None).await;
    assert!(wrong_state(&reply), "over the whole track already: {reply:?}");
}

/// The lane's entries go by the selection of the session's view: off with the reason where they would do nothing
/// (TL-361).
#[tokio::test(start_paused = true)]
async fn the_entries_of_a_lanes_span_go_by_the_shared_selection() {
    let bench = Bench::new();
    let session = bench.served.session();
    let cx = Bench::person();
    let track = two_files(&bench).await;
    session.analyses().start_span(&cx, track, inside(), SMALL.into()).await.expect("begun");
    all_done(&bench).await;
    let (output, _) = parts(&bench).await;
    let offered = async || {
        let offers = session.analyses().offers(&cx, output).await.expect("listed").into_inner();
        let ours = offers.into_iter().filter(|offer| sw_jobs::respan::Entry::of(offer.id.as_str()).is_some());
        ours.map(|offer| (offer.label.as_str().to_owned(), offer.off.is_none())).collect::<Vec<_>>()
    };
    let expected = |selection| {
        [
            ("Compute the whole track", true),
            ("Compute the selection", selection),
            ("Show it", true),
        ]
        .map(|(label, on)| (label.to_owned(), on))
    };
    assert_eq!(offered().await, expected(false), "nothing is selected");
    let wider = TimeRange::new(ms(5), ms(40)).expect("a range");
    for (range, on) in [(wider, true), (inside(), false)] {
        let selection = SelectionOwned {
            items: MaxLen::new(Vec::new()).expect("empty"),
            range: Some(range),
            tracks: MaxLen::new(Vec::new()).expect("empty"),
        };
        bench.served.view().select(&cx, selection).await.expect("selected");
        assert_eq!(offered().await, expected(on), "{range:?} selected");
    }
}
