//! The channels of a logic analyzer streamed onto digital lanes over the command API, against the fake probe (LA-2).

use crate::Bench;
use crate::reads::{everything, listed, page, query, span};
use crate::record::{TURNS_MAX, sources};
use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;
use sw_api::Scopewright as _;
use sw_api_types::{LookupError, SourceRefOwned};
use sw_capture::{Tick, TickSpan, Ticks};
use sw_capture_api::TrackKind;
use sw_fake_logic::{FakeProbe, stream_chunks};
use sw_reader::SampleReader;
use sw_session_api::{JobId, JobInfoOwned, JobStateOwned, Jobs as _, Logic as _, Project as _, Session as _, SessionError};
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_logic_analyzer::{CaptureConfigOwned, Encoding, StreamChunkOwned, StreamConfigOwned, TriggerOwned};
use ww_si::units::Channel;
use ww_si::{Count, Hertz, Index, Second};

/// The samples of a test's signal.
const SAMPLES: usize = 600;
/// The samples of a chunk.
const CHUNK: usize = 100;
/// The time from one sample to the next at 10 MHz, in ns.
const PERIOD: i64 = 100;
/// The time of the first sample on the session's clock, in ns.
const BEGINS: i64 = 900_000_000;

/// A probe as `la0`, whose clock tells 1 s, as the session's.
async fn mounted(bench: &Bench) -> Arc<FakeProbe> {
    let probe = Arc::new(FakeProbe::new());
    bench.commands.mount("la0", probe.clone()).expect("la0 is a role");
    tokio::time::advance(Duration::from_secs(1)).await;
    probe.set_clock(Some(Second::milli(1_000_u32)));
    probe
}

async fn with_probe() -> (Bench, Arc<FakeProbe>) {
    let bench = Bench::new();
    let probe = mounted(&bench).await;
    (bench, probe)
}

fn source(path: &str) -> SourceRefOwned {
    sources("la0", &[path]).into_inner().remove(0)
}

fn four_channels<const MAX: usize>() -> MaxLen<Vec<Index<Channel, u8>>, MAX> {
    MaxLen::new((0..4).map(Index::new).collect()).expect("few channels")
}

/// The first four channels at 10 MHz.
fn config(encoding: Encoding) -> StreamConfigOwned {
    StreamConfigOwned {
        channels: four_channels(),
        rate: Hertz::mega(10_u32),
        encoding,
        flush_interval: None,
        threshold: None,
    }
}

/// A capture of the same channels.
fn capture() -> CaptureConfigOwned {
    CaptureConfigOwned {
        channels: four_channels(),
        rate: Hertz::mega(10_u32),
        samples: Count::new(100),
        pre_trigger: Count::new(0),
        threshold: None,
        trigger: TriggerOwned::Now,
        trigger_out: false,
    }
}

/// A word for each sample, whose bits change at different times.
fn signal() -> Vec<u32> {
    (0_u32..).take(SAMPLES).map(|at| (at * 7 / 5) % 16).collect()
}

/// The levels of the four channels in `signal`, those of each sample together.
fn pins(signal: &[u32]) -> Vec<bool> {
    signal.iter().flat_map(|word| (0..4).map(move |pin| (word >> pin) & 1 == 1)).collect()
}

/// The chunks of [signal], the first sample with the index `first`.
fn chunks(encoding: Encoding, first: u32) -> Vec<StreamChunkOwned> {
    stream_chunks(encoding, 4, (first, &signal()), CHUNK)
}

/// Sends `chunks`, the first sample taken at 900 ms of the device.
fn send(probe: &FakeProbe, chunks: &[StreamChunkOwned]) {
    for chunk in chunks {
        probe.streamer().send(chunk, Some(Second::milli(900_u32)));
    }
}

async fn stream(bench: &Bench, path: &str, config: StreamConfigOwned) -> Result<JobId, CallError<SessionError>> {
    bench.served.session().logic().stream(&Bench::person(), source(path), config).await
}

/// Captures the same channels.
async fn captured(bench: &Bench) -> Result<JobId, CallError<SessionError>> {
    bench.served.session().logic().capture(&Bench::person(), source("logic"), capture()).await
}

fn assert_busy(refused: &Result<JobId, CallError<SessionError>>) {
    assert!(matches!(refused, Err(CallError::Api(SessionError::AnalyzerBusy))), "{refused:?}");
}

/// What `refused` says, with all it holds.
fn told(refused: Result<JobId, CallError<SessionError>>) -> String {
    let error = refused.expect_err("it is refused");
    format!("{error} {error:?}")
}

/// Lets the tasks run for a while.
async fn turn() {
    tokio::time::advance(Duration::from_millis(10)).await;
    tokio::task::yield_now().await;
}

async fn job(bench: &Bench, id: JobId) -> JobInfoOwned {
    let jobs = bench.served.session().jobs().list(&Bench::person()).await.expect("the jobs are listed");
    jobs.into_inner().into_iter().find(|job| job.id == id).expect("the job is listed")
}

/// The state of the job `id` once it ended.
async fn ended(bench: &Bench, id: JobId) -> JobStateOwned {
    for _ in 0..TURNS_MAX {
        let state = job(bench, id).await.state;
        if state != JobStateOwned::Running {
            return state;
        }
        turn().await;
    }
    panic!("the job never ended: {:?}", job(bench, id).await);
}

async fn stop(bench: &Bench, id: JobId) -> JobStateOwned {
    bench.served.session().jobs().cancel(&Bench::person(), id).await.expect("it is stopped");
    ended(bench, id).await
}

/// The unbroken stretches on the lane of bits: when each begins from the first sample, in ns, and its levels.
async fn stretches(bench: &Bench) -> Vec<(i64, Vec<bool>)> {
    let lanes = listed(bench, everything()).await;
    let Some(lane) = lanes.iter().find(|info| info.kind == TrackKind::Series) else {
        return Vec::new();
    };
    let captures = bench.commands.captures();
    let reader = SampleReader::open(captures.store(), lane.track.run, lane.track.track).expect("it reads");
    let all = TickSpan::new(Tick(i64::MIN), Tick(i64::MAX)).expect("the longest span");
    let (mut stretches, mut buffer) = (Vec::new(), Vec::new());
    for piece in reader.pieces(all, Ticks(0)).expect("its pieces") {
        let mut levels = Vec::new();
        reader
            .visit::<bool>(piece.samples(), &mut buffer, |_, values| levels.extend_from_slice(values))
            .expect("they are bits");
        stretches.push((piece.start.0, levels));
    }
    stretches
}

/// The stretches once the lane has so many `samples`.
async fn grown(bench: &Bench, samples: usize) -> Vec<(i64, Vec<bool>)> {
    let mut last = Vec::new();
    for _ in 0..TURNS_MAX {
        last = stretches(bench).await;
        if last.iter().map(|(_, levels)| levels.len()).sum::<usize>() >= samples * 4 {
            return last;
        }
        turn().await;
    }
    panic!("the lane never had {samples} samples: {last:?}");
}

/// The marks of the captures: when each begins, in ns, and its line.
async fn marks(bench: &Bench) -> Vec<(i64, String)> {
    let lanes = listed(bench, everything()).await;
    let lane = lanes.iter().find(|info| info.name.as_str().starts_with("Capture")).expect("a lane of marks");
    let page = page(bench, query(lane.track, span(0, 3_600_000))).await;
    page.items.iter().map(|item| (item.at.raw(), item.line.as_str().to_owned())).collect()
}

fn mark(samples: usize) -> (i64, String) {
    (BEGINS, format!("CS, SCK, MOSI, MISO at 10 MHz, {samples} samples"))
}

async fn names(bench: &Bench) -> BTreeSet<String> {
    listed(bench, everything()).await.into_iter().map(|info| info.name.as_str().to_owned()).collect()
}

/// The error of a job that failed.
fn why(state: JobStateOwned) -> String {
    match state {
        JobStateOwned::Failed { error } => error.as_str().to_owned(),
        state => panic!("it did not fail: {state:?}"),
    }
}

#[tokio::test(start_paused = true)]
async fn both_encodings_grow_the_lane_of_the_signal_until_they_are_stopped() {
    for encoding in [Encoding::Raw, Encoding::Transitions] {
        let (bench, probe) = with_probe().await;
        let id = stream(&bench, "logic", config(encoding)).await.expect("it opens");
        assert_eq!(probe.streamer().config().expect("it was opened").encoding, encoding);
        let (all, signal) = (chunks(encoding, 0), signal());
        let (early, late) = all.split_at(all.len() / 2);
        send(&probe, early);
        assert_eq!(
            grown(&bench, SAMPLES / 2).await,
            [(0, pins(&signal[..SAMPLES / 2]))],
            "{encoding:?}: seen while it runs"
        );
        assert_eq!(job(&bench, id).await.state, JobStateOwned::Running);
        send(&probe, late);
        grown(&bench, SAMPLES).await;

        assert_eq!(stop(&bench, id).await, JobStateOwned::Done);
        assert!(!probe.streamer().is_open(), "the device stops sending");
        assert_eq!(stretches(&bench).await, [(0, pins(&signal))], "{encoding:?}: the recording stays");
        assert_eq!(marks(&bench).await, [mark(SAMPLES)]);
    }
}

#[tokio::test(start_paused = true)]
async fn lost_chunks_are_a_gap_and_the_time_after_them_is_right() {
    let signal = signal();
    // of raw words, the chunks 2 and 3; of transitions, what the second channel did in chunk 2
    for (encoding, lost, from) in [(Encoding::Raw, 2..4, 400), (Encoding::Transitions, 9..10, 300)] {
        let (bench, probe) = with_probe().await;
        let id = stream(&bench, "logic", config(encoding)).await.expect("it opens");
        let all = chunks(encoding, 0);
        send(&probe, &all[..lost.start]);
        probe.streamer().lose(Count::new(lost.len() as u64));
        send(&probe, &all[lost.end..]);
        let written = 200 + SAMPLES - from;
        let expected = [(0, pins(&signal[..200])), (from as i64 * PERIOD, pins(&signal[from..]))];
        assert_eq!(grown(&bench, written).await, expected, "{encoding:?}");
        assert_eq!(stop(&bench, id).await, JobStateOwned::Done);
        assert_eq!(marks(&bench).await, [mark(written)]);
    }
}

#[tokio::test(start_paused = true)]
async fn the_index_of_the_device_wraps_without_a_gap() {
    for encoding in [Encoding::Raw, Encoding::Transitions] {
        let (bench, probe) = with_probe().await;
        let id = stream(&bench, "logic", config(encoding)).await.expect("it opens");
        // within the second chunk
        send(&probe, &chunks(encoding, u32::MAX - 149));
        assert_eq!(grown(&bench, SAMPLES).await, [(0, pins(&signal()))], "{encoding:?}");
        assert_eq!(stop(&bench, id).await, JobStateOwned::Done);
    }
}

#[tokio::test(start_paused = true)]
async fn a_stream_stopped_before_a_sample_leaves_nothing() {
    let (bench, probe) = with_probe().await;
    let id = stream(&bench, "logic", config(Encoding::Raw)).await.expect("it opens");
    assert_eq!(stop(&bench, id).await, JobStateOwned::Cancelled);
    assert!(!probe.streamer().is_open());
    assert_eq!(names(&bench).await, BTreeSet::new());
}

#[tokio::test(start_paused = true)]
async fn the_recording_of_a_device_that_left_ends_there_and_says_so() {
    let (bench, probe) = with_probe().await;
    let id = stream(&bench, "logic", config(Encoding::Raw)).await.expect("it opens");
    send(&probe, &chunks(Encoding::Raw, 0)[..3]);
    probe.streamer().unplug();
    assert_eq!(why(ended(&bench, id).await), "the device disconnected");
    assert_eq!(stretches(&bench).await, [(0, pins(&signal()[..300]))]);
    assert_eq!(marks(&bench).await, [mark(300)]);
    // the analyzer is free again
    let again = stream(&bench, "logic", config(Encoding::Raw)).await.expect("it opens");
    stop(&bench, again).await;
}

#[tokio::test(start_paused = true)]
async fn a_chunk_out_of_order_ends_the_recording_before_it() {
    for encoding in [Encoding::Raw, Encoding::Transitions] {
        let (bench, probe) = with_probe().await;
        let id = stream(&bench, "logic", config(encoding)).await.expect("it opens");
        let mut all = chunks(encoding, 0);
        let of_one = all.len() / (SAMPLES / CHUNK);
        // the third chunk of the first channel comes before its second, and no loss is said
        all.swap(of_one, 2 * of_one);
        send(&probe, &all);
        assert_eq!(why(ended(&bench, id).await), "the device gave sample 200 where 100 was asked for", "{encoding:?}");
        assert_eq!(stretches(&bench).await, [(0, pins(&signal()[..CHUNK]))], "{encoding:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn an_analyzer_streams_or_captures_one_at_a_time_onto_one_lane() {
    let (bench, probe) = with_probe().await;
    probe.analyzer().set_signal(Second::milli(800_u32), signal());
    probe.analyzer().hold(true);
    let held = captured(&bench).await.expect("it is armed");
    assert_busy(&stream(&bench, "logic", config(Encoding::Raw)).await);
    assert_eq!(stop(&bench, held).await, JobStateOwned::Cancelled);
    probe.analyzer().hold(false);

    // the analyzer is named by either of its traits
    let streamed = stream(&bench, "streamer", config(Encoding::Raw)).await.expect("it opens");
    assert_busy(&stream(&bench, "logic", config(Encoding::Raw)).await);
    assert_busy(&captured(&bench).await);
    send(&probe, &chunks(Encoding::Raw, 0));
    grown(&bench, SAMPLES).await;
    assert_eq!(stop(&bench, streamed).await, JobStateOwned::Done);

    let lanes = names(&bench).await;
    assert_eq!(lanes.len(), 2, "the levels and the marks: {lanes:?}");
    let taken = captured(&bench).await.expect("it is armed");
    assert_eq!(ended(&bench, taken).await, JobStateOwned::Done);
    assert_eq!(names(&bench).await, lanes, "a capture lies on the lanes of the stream");
}

#[tokio::test(start_paused = true)]
async fn what_is_not_recorded_as_fast_as_it_comes_is_refused_with_the_limit() {
    let (bench, probe) = with_probe().await;
    let too_fast = StreamConfigOwned { rate: Hertz::mega(100_u32), ..config(Encoding::Transitions) };
    let past_the_link = StreamConfigOwned { rate: Hertz::mega(60_u32), ..config(Encoding::Raw) };
    let cases = [
        (too_fast, "4 channels are recorded at up to 50.000 MHz"),
        (past_the_link, "4 channels sample at up to 50 MHz"),
    ];
    for (config, reason) in cases {
        let refused = told(stream(&bench, "logic", config).await);
        assert!(refused.contains(reason), "{refused}");
        assert!(probe.streamer().config().is_none(), "the device is not asked");
    }
    // the device sets another rate than it was asked for
    probe.streamer().set_rate(Some(Hertz::mega(60_u32)));
    let refused = told(stream(&bench, "logic", config(Encoding::Raw)).await);
    assert!(refused.contains("4 channels are recorded at up to 50.000 MHz"), "{refused}");
    let elsewhere = stream(&bench, "clock", config(Encoding::Raw)).await;
    let unknown = LookupError::UnknownSource;
    assert!(
        matches!(&elsewhere, Err(CallError::Api(SessionError::Lookup { lookup })) if *lookup == unknown),
        "{elsewhere:?}"
    );
    let jobs = bench.served.session().jobs().list(&Bench::person()).await.expect("listed");
    assert!(jobs.is_empty(), "no job is left: {jobs:?}");
}

#[tokio::test(start_paused = true)]
async fn a_stream_ends_by_itself_before_the_disk_is_full() {
    let bench = Bench::on_files();
    // in memory it takes no disk
    let saved = crate::project::at(&bench.root.path().join("one.wwt"));
    bench.served.session().project().save_as(&Bench::person(), saved).await.expect("saved");
    bench.commands.answer_disk_left(Count::new(u64::MAX));
    let probe = mounted(&bench).await;
    let id = stream(&bench, "logic", config(Encoding::Raw)).await.expect("it opens");
    send(&probe, &chunks(Encoding::Raw, 0));
    grown(&bench, SAMPLES).await;

    bench.commands.answer_disk_left(Count::new(1 << 20));
    let full = "the disk has less than 1 GiB free";
    assert_eq!(why(ended(&bench, id).await), full);
    assert_eq!(stretches(&bench).await, [(0, pins(&signal()))], "the recording stays");
    let refused = told(stream(&bench, "logic", config(Encoding::Raw)).await);
    assert!(refused.contains(full), "{refused}");
}
