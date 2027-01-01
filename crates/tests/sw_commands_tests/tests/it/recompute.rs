//! `session.analyses.recompute` (TL-330): a stale result is computed again with the settings it has, a stale result it
//! reads before it; one that cannot be is refused with the reason its lane's entry gives.

use crate::analyses::{analysed, assert_matches_the_menu, known};
use crate::bursts::{ended, shows};
use crate::files::sound;
use crate::lanes::{done, onto, saw, track_of};
use crate::project::wrong_state;
use crate::reads::track;
use crate::record::{of_pw0, record, recorded};
use crate::split::{CHANNELS, a_round, converter, samples};
use crate::{Bench, TokioTasks};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use sw_analyses_api::{
    Analyses as _, AnalysisOfferOwned, BurstsSettings, Operator, OperatorInfoOwned, OperatorSettingsOwned, RateInfoOwned,
    RateSettingsOwned, ResultLane,
};
use sw_api::Scopewright as _;
use sw_api_types::{SessionTime, TapeRun, TrackId, TrackRef};
use sw_capture::eventfull_store::EventsWriter;
use sw_capture::{EventsTrack, Tick, TrackHints};
use sw_capture_api::Capture as _;
use sw_jobs::recompute::Off;
use sw_session_api::{JobStateOwned, Jobs as _, Session as _};
use sw_session_host::Tasks;
use wire_weaver::call::BoxFuture;
use ww_api::prelude::MaxLen;
use ww_si::{Index, Nanos};

/// The stream the tests record: its items are numbered from 0.
const CONSOLE: &str = "console[0].received";

fn ms(ms: i64) -> SessionTime {
    SessionTime::new(Nanos::new(ms * 1_000_000))
}

/// Events per 2 ms, a window every millisecond: not what a rate is by default.
fn fine() -> RateSettingsOwned {
    RateSettingsOwned::every(Nanos::new(2_000_000), Nanos::new(1_000_000))
}

/// Whether what the lane of `track` was computed from changed since, as the timeline marks it.
fn stale(bench: &Bench, track: TrackId) -> bool {
    let timeline = bench.commands.captures().store().timeline().expect("the timeline");
    !timeline.stale(track).expect("readable").is_empty()
}

/// The entry of the lane of `track` that computes it again, as the session offers it.
async fn entry(bench: &Bench, track: TrackId) -> Option<AnalysisOfferOwned> {
    let cx = Bench::person();
    assert_matches_the_menu(bench, &cx, track).await;
    let offers = bench.served.session().analyses().offers(&cx, track).await.expect("read").into_inner();
    offers.into_iter().find(|offer| sw_jobs::recompute::is_entry(offer.id.as_str()))
}

/// Why the lane of `track` is not computed again: what its entry says. The command must refuse it too.
async fn off(bench: &Bench, track: TrackId) -> String {
    let reply = bench.served.session().analyses().recompute(&Bench::person(), track).await;
    assert!(wrong_state(&reply), "refused as the entry is off: {reply:?}");
    let entry = entry(bench, track).await.expect("a result's lane has the entry");
    entry.off.expect("off").as_str().to_owned()
}

/// Lets the console say `text` a millisecond on; `count` items are recorded then.
async fn says(bench: &Bench, tape: TapeRun, (text, count): (&str, usize)) {
    tokio::time::advance(Duration::from_millis(1)).await;
    bench.device.consoles()[0].receive(text);
    recorded(bench, tape, count).await;
}

/// An event every millisecond of `range`, sealed: a rate reads what is sealed.
fn beats(writer: &mut EventsWriter, range: std::ops::Range<i64>) {
    for at in range {
        let tick = Tick(at * 1_000_000);
        writer.push(tick, tick, 0, &[]).expect("written");
    }
    writer.seal().expect("sealed");
}

/// A run of events, its rate cancelled halfway, then the rest of the events: the rate is stale.
async fn cancelled_rate(bench: &Bench) -> RateInfoOwned {
    let (session, cx) = (bench.served.session(), Bench::person());
    let mut capture = bench.commands.captures().begin(1).expect("a run");
    let shape = EventsTrack {
        label: "beats",
        dimensions: &[],
        item_crate: sw_items::ITEMS_VERSION,
        item_path: "Text",
        item_wire: sw_items::WIRE,
        spans: false,
    };
    let (track, mut writer) = capture.add_events(&shape, TrackHints::default()).expect("a track");
    beats(&mut writer, 0..10);
    bench.commands.captures().show(capture.id()).expect("on its track");
    let input = TrackRef { run: capture.id(), track };
    let job = session.analyses().start(&cx, input, Some(ResultLane(0)), fine().into()).await.expect("begun");
    a_round().await;
    session.jobs().cancel(&cx, job).await.expect("it runs");
    assert_eq!(ended(bench, job).await, JobStateOwned::Cancelled);
    beats(&mut writer, 10..30);
    drop(writer);
    capture.close().expect("closed");
    let rate = analysed(&session, &cx).await.rates.remove(0);
    assert!(rate.windows.get() > 0, "it counted the first events");
    assert!(stale(bench, rate.output.track), "its input took more after it ended");
    rate
}

#[tokio::test(start_paused = true)]
async fn a_result_followed_to_the_stop_is_up_to_date() {
    let bench = Bench::new();
    let (session, cx) = (bench.served.session(), Bench::person());
    let tape = record(&bench, of_pw0(&[CONSOLE])).await.expect("a tape");
    says(&bench, tape, ("boot", 1)).await;
    let input = track(&bench, CONSOLE).await;
    let job = session.analyses().start(&cx, input, Some(ResultLane(0)), fine().into()).await.expect("begun");
    says(&bench, tape, ("ready", 2)).await;
    bench.served.capture().stop(&cx, None).await.expect("it records");
    assert_eq!(ended(&bench, job).await, JobStateOwned::Done);
    let lane = analysed(&session, &cx).await.rates[0].output.track;
    assert!(!stale(&bench, lane), "it read all there is, though the run is open until a save");
    assert!(off(&bench, lane).await.starts_with("Nothing to compute again"));
}

#[tokio::test(start_paused = true)]
async fn a_result_its_input_outgrew_is_computed_again_with_its_settings() {
    let bench = Bench::new();
    let (session, cx) = (bench.served.session(), Bench::person());
    let before = cancelled_rate(&bench).await;
    let lane = before.output.track;
    assert_eq!(entry(&bench, lane).await.expect("offered").off, None);
    let store = bench.commands.captures().store().clone();
    let recorded_on = sw_jobs::Known { recording: Some(before.input.run), ..known(&bench, &cx).await };
    let refused = sw_jobs::recompute::plan(&store, &recorded_on, lane);
    assert!(matches!(refused, Err(Off::Recording)), "while its input is recorded: {refused:?}");

    let again = session.analyses().recompute(&cx, lane).await.expect("begun");
    assert_eq!(ended(&bench, again).await, JobStateOwned::Done);
    let rates = analysed(&session, &cx).await.rates;
    let [after] = rates.as_slice() else {
        panic!("one result in place of the other: {rates:?}")
    };
    assert_eq!((after.output.track, after.job), (lane, Some(again)), "on its own lane");
    assert_ne!(after.output.run, before.output.run, "computed anew");
    assert_eq!(after.settings, fine(), "with the settings it had");
    assert!(after.windows > before.windows, "to the end of the recording");
    assert!(!stale(&bench, lane));
    assert!(off(&bench, lane).await.starts_with("Nothing to compute again"));
}

/// The first channel, as it is, on a track called `label`.
fn channel(label: &str) -> OperatorSettingsOwned {
    OperatorSettingsOwned {
        operator: Operator::Channel(Index::new(0)),
        label: Some(MaxLen::new(label.to_owned()).expect("a short label")),
    }
}

/// The session's one operator that reads the track of `input`.
async fn reader(bench: &Bench, input: TrackId) -> OperatorInfoOwned {
    let mut operators = analysed(&bench.served.session(), &Bench::person()).await.operators;
    operators.retain(|operator| operator.input.track == input);
    let [one] = operators.as_slice() else {
        panic!("one reads it: {operators:?}")
    };
    one.clone()
}

/// A converter recorded to its end, its first channel followed until that job was cancelled halfway, and the channel of
/// that one: the track recorded and the two results.
async fn chain(bench: &Bench) -> [TrackRef; 3] {
    let (session, cx) = (bench.served.session(), Bench::person());
    let (capture, mut writer, input) = converter(bench, CHANNELS);
    writer.push_samples(&samples(0..10)).expect("written");
    let start = async |input, label| {
        let settings = channel(label).into();
        session.analyses().start(&cx, input, Some(ResultLane(0)), settings).await.expect("begun")
    };
    let followed = start(input, "first").await;
    a_round().await;
    session.jobs().cancel(&cx, followed).await.expect("it runs");
    assert_eq!(ended(bench, followed).await, JobStateOwned::Cancelled);
    writer.push_samples(&samples(10..30)).expect("written");
    drop(writer);
    capture.close().expect("closed");
    let first = reader(bench, input.track).await.output;
    done(bench, [Some(start(first, "second").await)]).await;
    [input, first, reader(bench, first.track).await.output]
}

#[tokio::test(start_paused = true)]
async fn a_chain_is_computed_again_from_the_stale_result_down() {
    for from_the_end in [true, false] {
        let bench = Bench::new();
        let (session, cx) = (bench.served.session(), Bench::person());
        let [input, first, second] = chain(&bench).await;
        assert!(stale(&bench, first.track), "it ended before what it reads");
        assert!(!stale(&bench, second.track), "the second's own input is as it was");
        let asked = if from_the_end { second.track } else { first.track };
        assert_eq!(entry(&bench, asked).await.expect("offered").off, None);

        let job = session.analyses().recompute(&cx, asked).await.expect("begun");
        let begun = [reader(&bench, input.track).await.job, reader(&bench, first.track).await.job];
        assert_eq!(begun[usize::from(from_the_end)], Some(job), "the job of the lane asked for");
        done(&bench, begun).await;
        let new_first = reader(&bench, input.track).await;
        let new_second = reader(&bench, first.track).await;
        assert_ne!(new_first.output.run, first.run, "computed anew");
        assert_ne!(new_second.output.run, second.run, "what reads it is computed again too");
        assert_eq!((new_first.samples.get(), new_second.samples.get()), (30, 30), "to the end of the recording");
        assert_eq!(new_second.input, new_first.output, "the second reads the new first");
        assert_eq!((new_first.output.track, new_second.output.track), (first.track, second.track), "on their lanes");
        assert!(!stale(&bench, first.track) && !stale(&bench, second.track));
        let store = bench.commands.captures().store().clone();
        assert!(!shows(&store, first.run) && !shows(&store, second.run), "the old results are gone");
    }
}

#[tokio::test(start_paused = true)]
async fn a_result_under_another_run_and_a_track_without_one_are_refused() {
    let bench = Bench::new();
    let (session, cx) = (bench.served.session(), Bench::person());
    let input = track_of(&bench, sound(&bench, &saw(&bench, "first.wav"), Some(ms(0))).await.run);
    let job = session
        .analyses()
        .start(&cx, input, Some(ResultLane(0)), BurstsSettings::DEFAULT.into())
        .await
        .expect("begun");
    done(&bench, [Some(job)]).await;
    let lane = analysed(&session, &cx).await.bursts[0].output.track;
    assert!(off(&bench, lane).await.starts_with("Nothing to compute again"));

    onto(&bench, &saw(&bench, "second.wav"), input, ms(20)).await;
    let jobs = session.jobs().list(&cx).await.expect("listed").into_inner();
    done(&bench, jobs.into_iter().map(|job| Some(job.id))).await;
    assert!(stale(&bench, lane), "the second file covers the end of the first");
    assert!(off(&bench, lane).await.starts_with("Another run lies over"));

    assert!(entry(&bench, input.track).await.is_none(), "a sound is no result");
    assert!(wrong_state(&session.analyses().recompute(&cx, input.track).await));
}

/// A stale rate ([cancelled_rate]) and the first channel of it, which read all that rate holds: up to date itself, it
/// offers Compute again for the rate it reads.
async fn rate_and_reader(bench: &Bench) -> (RateInfoOwned, OperatorInfoOwned) {
    let (session, cx) = (bench.served.session(), Bench::person());
    let rate = cancelled_rate(bench).await;
    let settings = channel("counted").into();
    let job = session.analyses().start(&cx, rate.output, Some(ResultLane(0)), settings).await.expect("begun");
    done(bench, [Some(job)]).await;
    let read = reader(bench, rate.output.track).await;
    assert!(read.samples.get() > 0 && stale(bench, rate.output.track) && !stale(bench, read.output.track));
    assert_eq!(entry(bench, read.output.track).await.expect("offered").off, None);
    (rate, read)
}

/// The error the job of `of` failed with; `None` for one that did not.
async fn failure(bench: &Bench, of: Option<sw_session_api::JobId>) -> Option<String> {
    let job = bench.served.session().jobs().one(&Bench::person(), of?).await.expect("listed");
    match job.state {
        JobStateOwned::Failed { error } => Some(error.as_str().to_owned()),
        _ => None,
    }
}

/// The new rate holds nothing as its reader begins over it: that one shows what it read before until its new part holds
/// something, never an empty lane.
#[tokio::test(start_paused = true)]
async fn what_reads_a_rate_computed_again_shows_until_its_new_one_does() {
    let bench = Bench::new();
    let (session, cx) = (bench.served.session(), Bench::person());
    let store = bench.commands.captures().store().clone();
    let (rate, read) = rate_and_reader(&bench).await;
    let lane = read.output.track;

    session.analyses().recompute(&cx, rate.output.track).await.expect("begun");
    assert!(shows(&store, rate.output.run), "the rate before shows until the new one has a window");
    assert!(shows(&store, read.output.run), "and so does what reads it");
    for _ in 0..100 {
        let now = reader(&bench, rate.output.track).await;
        assert_eq!(now.output.track, lane, "its lane is there all the time");
        assert!(shows(&store, now.output.run) || shows(&store, read.output.run), "and shows a result");
        assert_eq!(failure(&bench, now.job).await, None, "it follows by itself: nothing failed");
        if !session
            .jobs()
            .list(&cx)
            .await
            .expect("listed")
            .iter()
            .any(|job| job.state == JobStateOwned::Running)
        {
            break;
        }
        tokio::task::yield_now().await;
    }
    let after = reader(&bench, rate.output.track).await;
    done(&bench, [after.job]).await;
    let after = reader(&bench, rate.output.track).await;
    assert_ne!(after.output.run, read.output.run, "computed over the new rate");
    assert_eq!(after.settings, read.settings);
    assert!(after.samples > read.samples, "to the end of the new rate");
    assert!(!shows(&store, read.output.run) && !shows(&store, rate.output.run), "the old ones went");
    assert!(!stale(&bench, lane) && !stale(&bench, rate.output.track));
}

/// The test's runtime, out of threads for the jobs of operators while [Self::out] is set.
#[derive(Default)]
struct OutOfThreads {
    out: AtomicBool,
}

impl Tasks for OutOfThreads {
    fn spawn(&self, name: &str, work: BoxFuture<'static, ()>) -> std::io::Result<()> {
        if name == "sw-operator" && self.out.load(Ordering::SeqCst) {
            return Err(std::io::ErrorKind::WouldBlock.into());
        }
        TokioTasks.spawn(name, work)
    }
    fn blocking(&self, name: &str, work: Box<dyn FnOnce() + Send>) -> std::io::Result<()> {
        TokioTasks.blocking(name, work)
    }
}

/// A reader whose new job fails stays, stale, and that job says why; Compute again on its own lane computes it over the
/// new rate once a job can run.
#[tokio::test(start_paused = true)]
async fn a_reader_whose_job_fails_stays_stale_and_says_why() {
    let tasks = Arc::new(OutOfThreads::default());
    let bench = Bench::on_files_on(tasks.clone());
    let (session, cx) = (bench.served.session(), Bench::person());
    let store = bench.commands.captures().store().clone();
    let (rate, read) = rate_and_reader(&bench).await;
    tasks.out.store(true, Ordering::SeqCst);

    let job = session.analyses().recompute(&cx, rate.output.track).await.expect("begun");
    done(&bench, [Some(job)]).await;
    a_round().await;
    let left = reader(&bench, rate.output.track).await;
    assert_eq!((left.output, left.samples), (read.output, read.samples), "as it was");
    assert!(shows(&store, read.output.run) && stale(&bench, read.output.track), "shown, stale");
    assert_eq!(failure(&bench, left.job).await.as_deref(), Some("no task started"));
    assert_eq!(entry(&bench, read.output.track).await.expect("offered").off, None);

    tasks.out.store(false, Ordering::SeqCst);
    let job = session.analyses().recompute(&cx, read.output.track).await.expect("begun");
    done(&bench, [Some(job)]).await;
    let after = reader(&bench, rate.output.track).await;
    assert_eq!(after.output.track, read.output.track);
    assert!(after.samples > read.samples, "to the end of the new rate");
    assert!(!shows(&store, read.output.run) && !stale(&bench, read.output.track), "replaced");
}

/// A new result cancelled before it wrote anything gives the lanes back as they were.
#[tokio::test(start_paused = true)]
async fn a_result_cancelled_before_it_shows_leaves_the_ones_before() {
    let bench = Bench::new();
    let (session, cx) = (bench.served.session(), Bench::person());
    let store = bench.commands.captures().store().clone();
    let (rate, read) = rate_and_reader(&bench).await;

    let job = session.analyses().recompute(&cx, rate.output.track).await.expect("begun");
    session.jobs().cancel(&cx, job).await.expect("it runs");
    assert_eq!(ended(&bench, job).await, JobStateOwned::Cancelled);
    let rates = analysed(&session, &cx).await.rates;
    assert_eq!(rates.iter().map(|rate| rate.output).collect::<Vec<_>>(), [rate.output], "the one before");
    assert!(shows(&store, rate.output.run) && stale(&bench, rate.output.track));
    // the new part begun over the cancelled rate finds nothing in it and gives its place back too
    if let Some(job) = reader(&bench, rate.output.track).await.job {
        ended(&bench, job).await;
    }
    let left = reader(&bench, rate.output.track).await;
    assert_eq!((left.input, left.output), (read.input, read.output));
    assert!(shows(&store, read.output.run) && !stale(&bench, read.output.track));
}
