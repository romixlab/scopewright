//! A sound card's stream recorded on a thread of its own onto a run, gaps marked and the device's end told (DEV-19).

use eventfull_audio_in::{
    AudioInput as _, CaptureStream as _, Container, EventOwned, FakeEndpoint, FakeInput, FakeStep, Format, NoticeOwned, Period,
    SourceOwned, TakeOwned, UMC202HD_ID,
};
use eventfull_audio_record::{RecorderOptions, Recording};
use eventfull_core::RunId;
use eventfull_store::{MemoryBound, RunOptions, Store, StoreOptions};
use eventfull_time::ClockKey;
use std::sync::{Arc, mpsc};
use std::time::Duration;
use sw_sound_take::{SoundTake, TakeCalls, Taken};
use ww_si::Nanos;

/// What the UMC202HD delivers at 192 kHz.
const FORMAT: Format = Format::int(192_000, 2, Container::bounded(32), 24).with_mask(0x3);

/// How long a test waits for a take to end by itself.
const ENDS_WITHIN: Duration = Duration::from_secs(10);

fn memory() -> Arc<Store> {
    Arc::new(Store::memory(StoreOptions::deterministic(), MemoryBound::default()).expect("a memory store"))
}

/// How a take ended, where its run stood on the session's time, each notice it told, and how it stood each time it was
/// told.
struct Heard {
    stands: mpsc::Receiver<(RunId, ClockKey, Nanos<i64>)>,
    ended: mpsc::Receiver<Taken>,
    told: mpsc::Receiver<NoticeOwned>,
    stood: mpsc::Receiver<TakeOwned>,
}

/// Begins a take of `endpoint` at [FORMAT] in `store`.
fn take(store: &Arc<Store>, endpoint: FakeEndpoint) -> (SoundTake, Heard) {
    let input = FakeInput::new(endpoint);
    let stream = input.open(UMC202HD_ID, FORMAT, Period::Default).expect("opens");
    let listed = input.endpoints().expect("lists").remove(0);
    let source = SourceOwned::new(stream.info().clone(), listed, input.state(UMC202HD_ID).expect("a state"), "");
    let (end, ended) = mpsc::channel();
    let (hear, told) = mpsc::channel();
    let options = RecorderOptions::new(RunOptions::deterministic(), 1);
    let (stand, stood) = mpsc::channel();
    let (set, stands) = mpsc::channel();
    let calls = TakeCalls {
        stands: Box::new(move |recorder, before| set.send((recorder.run(), recorder.clock().key(), before)).expect("the test listens")),
        notice: Box::new(move |notice| hear.send(notice).expect("the test listens")),
        so_far: Box::new(move |take| stand.send(take).expect("the test listens")),
        done: Box::new(move |result| end.send(result).expect("the test waits")),
    };
    let take = SoundTake::begin(store, (Box::new(stream), &source), options, calls).expect("begins");
    (take, Heard { stands, ended, told, stood })
}

#[test]
fn a_device_gone_ends_the_take_with_its_gap_marked_and_told() {
    let store = memory();
    let endpoint = FakeEndpoint::umc202hd().with_step(5, FakeStep::Skip(3)).with_step(20, FakeStep::Gone);
    let (take, heard) = take(&store, endpoint);
    let taken = heard.ended.recv_timeout(ENDS_WITHIN).expect("ends by itself");
    assert!(taken.failed.is_none(), "a device gone is no failure: {taken:?}");
    assert_eq!(taken.run, take.run());
    let notices = take.notices();
    assert_eq!(heard.told.try_iter().collect::<Vec<_>>(), notices, "each notice told as it came");
    let events: Vec<&EventOwned> = notices
        .iter()
        .map(|notice| match notice {
            NoticeOwned::Stream { event } => event,
            other => panic!("only the stream's events while it runs: {other:?}"),
        })
        .collect();
    assert!(matches!(events.first(), Some(EventOwned::Discontinuity { .. })), "{notices:?}");
    assert!(matches!(events.last(), Some(EventOwned::Stopped { .. })), "the device's end told: {notices:?}");
    let recording = Recording::open(&store, taken.run).expect("a recording");
    assert_eq!(recording.source().stream.format, FORMAT, "the samples as delivered: 24 valid bits in 32");
    assert_eq!(recording.segments().len(), 2, "the skip a gap between two segments");
    let stood: Vec<TakeOwned> = heard.stood.try_iter().collect();
    let (first, last) = (stood.first().expect("told at its start"), stood.last().expect("told closed"));
    assert!(first.marks.is_empty(), "nothing happened yet: {first:?}");
    assert_eq!(last, &taken.finished.expect("closed").take, "told once more as it closed");
    assert_eq!(last.marks.len(), 2, "the gap and the device's end: {last:?}");
    assert!(last.stored.get() > 0, "its size in the store read: {last:?}");
    assert!(stood.iter().any(|take| take.marks.len() == 1), "the gap told while it ran: {stood:?}");
    take.stop().expect("joins");
}

#[test]
fn a_stop_closes_the_run_with_what_came_before() {
    let store = memory();
    let (take, heard) = take(&store, FakeEndpoint::umc202hd());
    std::thread::sleep(Duration::from_millis(30));
    let run = take.run();
    take.stop().expect("joins");
    let taken = heard.ended.recv_timeout(ENDS_WITHIN).expect("told");
    assert_eq!((taken.run, taken.finished.is_some(), taken.failed.is_none()), (run, true, true));
    let recording = Recording::open(&store, run).expect("a recording");
    let block = Nanos::new(10_000_000);
    let start = |before| (run, taken.clock, before);
    assert_eq!(
        heard.stands.try_iter().collect::<Vec<_>>(),
        [start(Nanos::new(0)), start(block)],
        "as it begins, then a block before its first block came"
    );
    assert!(!recording.segments().is_empty(), "blocks came before the stop");
}
