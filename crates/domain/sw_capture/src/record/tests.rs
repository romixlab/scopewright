//! A lane whose stream ends and is opened again, its device's clock followed, against a store in memory.

use super::*;
use crate::{Capture, Captures, EventsTrack, RunId, SessionClock, TrackHints, TrackId};
use core::sync::atomic::{AtomicI64, Ordering};
use futures_channel::mpsc::{Sender, channel};
use futures_lite::future::{block_on, poll_once};
use sw_clock::ClockFollower;
use wire_weaver::observe::ObserveEnd;
use wire_weaver::stream::Session;
use ww_si::Nanos;

const SECOND: i64 = 1_000_000_000;

/// How often a test polls the recorder: more than any of its streams has items.
const TURNS: usize = 8;

/// A track of texts.
const TEXT: EventsTrack<'_> = EventsTrack {
    label: "text",
    dimensions: &[],
    item_crate: sw_items::ITEMS_VERSION,
    item_path: "Text",
    item_wire: sw_items::WIRE,
    spans: false,
};

/// What a [Bench]'s stream gives once it is opened again: one after the other, then `None`.
type Again = Vec<Items>;

/// One track being recorded, at the time the test sets.
struct Bench {
    now: Arc<AtomicI64>,
    recorder: Option<Recorder>,
    task: RecorderTask,
    run: RunId,
    track: TrackId,
    /// The run stays open while it is written.
    _capture: Capture,
    captures: Captures,
}

impl Bench {
    /// Records `items`, their device's clock read as `clock` when the recording begins.
    fn new(items: Items, clock: Option<DeviceClock>) -> Self {
        let captures = Captures::in_memory(SessionClock::new([1; 16], Tick(0))).expect("a store in memory");
        let mut capture = captures.begin(1).expect("a run");
        let (track, writer) = capture.add_events(&TEXT, TrackHints::default()).expect("a track");
        let now = Arc::new(AtomicI64::new(0));
        let told = now.clone();
        let input = Input {
            name: "pw0 text".to_owned(),
            items,
            writer,
            clock,
            stamp: None,
            extent: None,
            entries: None,
        };
        let (recorder, task) = Recorder::new(vec![input], Arc::new(move || Tick(told.load(Ordering::Relaxed))));
        Self {
            now,
            recorder: Some(recorder),
            task,
            run: capture.id(),
            track,
            _capture: capture,
            captures,
        }
    }

    /// Lets the recorder write what is there at `now`; whether it is done.
    fn turn(&mut self, now: i64) -> bool {
        self.now.store(now, Ordering::Relaxed);
        (0..TURNS).any(|_| block_on(poll_once(&mut self.task)).is_some())
    }

    /// The items written: when each starts, and its bytes.
    fn items(&self) -> Vec<(i64, Vec<u8>)> {
        let store = self.captures.store();
        let snapshot = store.snapshot().expect("the store is readable");
        let run = snapshot.runs.get(&self.run).expect("the run is there");
        let track = run.tracks.get(&self.track).expect("its track is there");
        let read = track.items(None, store.cache()).expect("the track reads");
        read.items.into_iter().map(|item| (item.start, item.payload)).collect()
    }

    fn gaps(&self) -> Vec<(i64, i64)> {
        let gaps = self.captures.store().gaps(self.run, self.track);
        gaps.into_iter().map(|gap| (gap.start().0, gap.end().0)).collect()
    }
}

/// A stream a test sends into; dropping the sender ends it.
fn stream<T: Send + 'static>() -> (Sender<Result<T, wire_weaver::call::Error>>, ItemStream<T>) {
    let (send, items) = channel(TURNS);
    (send, Box::pin(items))
}

/// `items` that go on with `again`, on a clock that is never read.
fn kept(items: Items, again: Again) -> Items {
    let mut again = again.into_iter();
    Items::Kept {
        items: Box::new(items),
        again: Box::new(move || Box::pin(core::future::ready(again.next()))),
        clock: Arc::new(|| None),
    }
}

/// An item of a counted stream whose first unit the device took at `t`.
fn taken(t: Second, value: u8) -> Positioned<Vec<u8>> {
    Positioned::Item {
        pos: 0,
        units: 1,
        t: Some(t),
        clock_epoch: None,
        run: Delivered::Live,
        value: vec![value],
    }
}

#[test]
fn a_stream_that_ended_goes_on_with_a_gap() {
    let (mut before, first) = stream();
    let (mut after, second) = stream();
    let mut bench = Bench::new(kept(Items::Plain(first), vec![Items::Plain(second)]), None);
    before.try_send(Ok(vec![1])).expect("it is recorded");
    assert!(!bench.turn(10), "the stream is open");
    drop(before);
    assert!(!bench.turn(20), "the lane goes on");
    after.try_send(Ok(vec![2])).expect("it is opened again");
    bench.turn(30);
    after.try_send(Ok(vec![3])).expect("it is recorded");
    bench.turn(40);
    assert_eq!(bench.items(), [(10, vec![1]), (30, vec![2]), (40, vec![3])]);
    assert_eq!(bench.gaps(), [(11, 30)], "from just after the last item to the first one that came again");
}

#[test]
fn the_head_times_of_a_stream_opened_again_start_over() {
    let (mut before, first) = stream();
    let (mut after, second) = stream();
    let mut bench = Bench::new(kept(Items::Positioned(first), vec![Items::Positioned(second)]), None);
    before.try_send(Ok(Positioned::Session(Session::new(1, 0)))).expect("it is recorded");
    before.try_send(Ok(taken(Second::micro(100_u32), 1))).expect("it is recorded");
    bench.turn(1_000_000);
    drop(before);
    bench.turn(2_000_000);
    // The device started anew: its count is behind the first item's.
    after.try_send(Ok(Positioned::Session(Session::new(2, 0)))).expect("it is opened again");
    after.try_send(Ok(taken(Second::micro(5_u32), 2))).expect("it is opened again");
    bench.turn(3_000_000);
    assert_eq!(bench.items(), [(1_000_000, vec![1]), (3_000_000, vec![2])]);
    assert_eq!(bench.gaps(), [(1_000_001, 3_000_000)]);
}

#[test]
fn a_stream_that_never_opens_again_ends_the_recorder() {
    let (mut before, first) = stream();
    let mut bench = Bench::new(kept(Items::Plain(first), Vec::new()), None);
    before.try_send(Ok(vec![1])).expect("it is recorded");
    assert!(!bench.turn(10), "the stream is open");
    drop(before);
    assert!(bench.turn(20), "nothing is left to record");
    assert_eq!(bench.items(), [(10, vec![1])], "what was recorded stays");
}

#[test]
fn a_stop_ends_the_wait_for_the_device() {
    let (before, first) = stream();
    let items = Items::Kept {
        items: Box::new(Items::Plain(first)),
        again: Box::new(|| Box::pin(core::future::pending())),
        clock: Arc::new(|| None),
    };
    let mut bench = Bench::new(items, None);
    drop(before);
    assert!(!bench.turn(10), "it waits for the device");
    drop(bench.recorder.take());
    assert!(bench.turn(20), "the recording stopped");
}

#[test]
fn the_first_value_of_a_sampled_property_is_written_when_its_device_leaves() {
    let (mut before, updates) = stream();
    let (_after, again) = stream();
    let again = Items::Observed { updates: again, sampled: true };
    let mut bench = Bench::new(kept(Items::Observed { updates, sampled: true }, vec![again]), None);
    before.try_send(Ok(Observed::Value { index: 1, t: None, value: vec![7] })).expect("it is observed");
    bench.turn(10);
    assert!(bench.items().is_empty(), "samples with their times may follow");
    before.try_send(Ok(Observed::Ended(ObserveEnd::DeviceGone))).expect("it is observed");
    assert!(!bench.turn(20), "the lane goes on");
    assert_eq!(bench.items(), [(10, vec![7])], "at its arrival");
}

#[test]
fn items_stand_where_the_followed_clock_says() {
    let start = DeviceClock::read(Nanos::new(0), Tick(0), Tick(0)).expect("a time in range");
    let followed = Arc::new(Mutex::new(start));
    let told = followed.clone();
    let (mut send, items) = stream();
    let items = Items::Kept {
        items: Box::new(Items::Positioned(items)),
        again: Box::new(|| Box::pin(core::future::ready(None))),
        clock: Arc::new(move || Some(*crate::locked(&told))),
    };
    let mut bench = Bench::new(items, Some(start));
    send.try_send(Ok(taken(Second::milli(1_000_u32), 1))).expect("it is recorded");
    bench.turn(SECOND);

    // The device's clock is 1 ms behind after 10 s. The clock makes up for it by the next reading, 10 s later.
    let read = Tick(10 * SECOND + 1_000_000);
    let clock = ClockFollower::new(start).read(Nanos::new(10_000_000_000), read, read);
    *crate::locked(&followed) = clock.expect("a reading that counts");
    send.try_send(Ok(taken(Second::milli(20_000_u32), 2))).expect("it is recorded");
    bench.turn(20 * SECOND + 2_000_000);
    assert_eq!(bench.items(), [(SECOND, vec![1]), (20 * SECOND + 2_000_000, vec![2])]);
}
