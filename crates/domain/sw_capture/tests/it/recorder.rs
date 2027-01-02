//! A lane whose stream ends and is opened again, its device's clock followed, against a store in memory.

use core::sync::atomic::{AtomicI64, Ordering};
use futures_channel::mpsc::{Sender, channel};
use futures_lite::future::{block_on, poll_once};
use std::sync::{Arc, Mutex};
use sw_capture::{Capture, Captures, EventsTrack, RunId, Tick, TrackId};
use sw_clock::ClockFollower;
use sw_clock::DeviceClock;
use sw_delay::Delay;
use sw_device_capture::{Input, Items, Recorder, RecorderTask};
use sw_session_clock::SessionClock;
use wire_weaver::call::ItemStream;
use wire_weaver::observe::ObserveEnd;
use wire_weaver::observe::Observed;
use wire_weaver::stream::{Cause, Positioned, Run as Delivered, Session};
use ww_si::Nanos;
use ww_si::Second;
use ww_tape::TrackRepeat;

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
        Self::of(TrackRepeat::Stream, items, clock)
    }

    /// Records `items` on a track whose value holds until the next.
    fn state(items: Items) -> Self {
        Self::of(TrackRepeat::STATE, items, None)
    }

    fn of(repeat: TrackRepeat, items: Items, clock: Option<DeviceClock>) -> Self {
        let captures = Captures::in_memory(SessionClock::new([1; 16], Tick(0))).expect("a store in memory");
        let mut capture = captures.begin(1).expect("a run");
        let (run, clock_number) = capture.writer();
        let def = TEXT.def((1, clock_number.get()), repeat, &[]);
        let track = eventfull_store::describe::track_def_id(&def);
        let writer = run.add_events_track(&def).expect("a track");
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
            meter: Some(captures.delays().meter("pw0", "text", track)),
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

    /// Where the value of its state track is unknown from, up to its next one.
    fn open_gap(&self) -> Option<i64> {
        self.captures.store().open_gap(self.run, self.track).map(|from| from.0)
    }

    /// How far its track is behind at `now`; `None` while nobody writes it.
    fn delay(&self, now: i64) -> Option<Delay> {
        self.captures.delays().readers().first()?.delay(Tick(now))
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

/// An item of the backfill run whose first unit the device took at `t`.
fn earlier(t: Second, value: u8) -> Positioned<Vec<u8>> {
    Positioned::Item {
        pos: 0,
        units: 1,
        t: Some(t),
        clock_epoch: None,
        run: Delivered::Backfill,
        value: vec![value],
    }
}

/// One unit lost in the live run.
fn live_gap() -> Positioned<Vec<u8>> {
    Positioned::Gap { run: Delivered::Live, at: 0, units: 1, cause: Cause::Device }
}

/// Session 1 resumed by its client, with a backfill run.
fn resumed_with_backfill() -> Positioned<Vec<u8>> {
    Positioned::Session(Session { live_from: 3, resume_from: Some(1), ..Session::new(1, 0) })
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
fn a_state_is_unknown_from_the_loss_of_its_stream_to_its_next_value() {
    let (mut before, first) = stream();
    let (mut after, second) = stream();
    let mut bench = Bench::state(kept(Items::Plain(first), vec![Items::Plain(second)]));
    before.try_send(Ok(vec![1])).expect("it is recorded");
    bench.turn(10);
    assert_eq!(bench.open_gap(), None, "the value holds");
    drop(before);
    bench.turn(20);
    assert_eq!(bench.open_gap(), Some(20), "it held up to the loss, and nobody knows it since");
    after.try_send(Ok(vec![1])).expect("it is opened again");
    bench.turn(30);
    assert_eq!(bench.open_gap(), None, "the next value ends it, also the same one");
    assert_eq!(bench.gaps(), [(20, 30)]);
}

#[test]
fn a_state_stays_unknown_when_the_recording_stops_while_its_device_is_away() {
    let (mut before, first) = stream();
    let mut bench = Bench::state(Items::Kept {
        items: Box::new(Items::Plain(first)),
        again: Box::new(|| Box::pin(core::future::pending())),
        clock: Arc::new(|| None),
    });
    before.try_send(Ok(vec![1])).expect("it is recorded");
    bench.turn(10);
    drop(before);
    bench.turn(20);
    drop(bench.recorder.take());
    assert!(bench.turn(40), "the recording stopped");
    assert_eq!(bench.open_gap(), Some(20));
}

#[test]
fn an_observed_state_is_unknown_while_the_link_is_down() {
    let (mut send, updates) = stream();
    let mut bench = Bench::state(Items::Observed { updates, sampled: false });
    let value = |index| Observed::Value { index, t: None, value: vec![7] };
    send.try_send(Ok(value(1))).expect("it is observed");
    bench.turn(10);
    send.try_send(Ok(Observed::Disconnected)).expect("it is observed");
    bench.turn(20);
    assert_eq!(bench.open_gap(), Some(20), "from the loss of the link");
    send.try_send(Ok(Observed::Resumed)).expect("it is observed");
    send.try_send(Ok(value(2))).expect("it is observed");
    bench.turn(30);
    assert_eq!((bench.open_gap(), bench.gaps()), (None, vec![(20, 30)]));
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

/// The session `session` of a stream resumed by its client after session 1 ended.
fn resumed(session: u32) -> Session {
    Session { ended: Some(1), ..Session::new(session, 0) }
}

#[test]
fn a_stream_resumed_in_another_session_has_a_gap() {
    let (mut send, items) = stream();
    let mut bench = Bench::new(Items::Positioned(items), None);
    send.try_send(Ok(Positioned::Session(Session::new(1, 0)))).expect("it is recorded");
    send.try_send(Ok(taken(Second::micro(100_u32), 1))).expect("it is recorded");
    bench.turn(1_000_000);
    send.try_send(Ok(Positioned::Disconnected)).expect("the link went down");
    send.try_send(Ok(Positioned::Session(Session::new(1, 1)))).expect("the same session goes on");
    send.try_send(Ok(taken(Second::micro(600_u32), 2))).expect("it is recorded");
    bench.turn(1_500_000);
    assert!(bench.gaps().is_empty(), "neither the first session nor the same one again lost anything");

    send.try_send(Ok(Positioned::Disconnected)).expect("the link went down");
    send.try_send(Ok(Positioned::Session(resumed(2)))).expect("the device started anew");
    bench.turn(2_000_000);
    send.try_send(Ok(taken(Second::micro(5_u32), 3))).expect("it is recorded");
    bench.turn(3_000_000);
    assert_eq!(bench.items(), [(1_000_000, vec![1]), (1_500_000, vec![2]), (3_000_000, vec![3])]);
    assert_eq!(
        bench.gaps(),
        [(1_500_001, 3_000_000)],
        "from just after the last item to the first of the new session"
    );
}

#[test]
fn a_state_is_unknown_from_another_session_to_its_next_value() {
    let (mut send, items) = stream();
    let mut bench = Bench::state(Items::Positioned(items));
    send.try_send(Ok(Positioned::Session(Session::new(1, 0)))).expect("it is recorded");
    send.try_send(Ok(taken(Second::micro(100_u32), 1))).expect("it is recorded");
    bench.turn(1_000_000);
    send.try_send(Ok(Positioned::Session(resumed(2)))).expect("the device started anew");
    bench.turn(2_000_000);
    assert_eq!(bench.open_gap(), Some(2_000_000), "nobody knows the value of the new session yet");
    send.try_send(Ok(taken(Second::micro(5_u32), 1))).expect("it is recorded");
    bench.turn(3_000_000);
    assert_eq!((bench.open_gap(), bench.gaps()), (None, vec![(2_000_000, 3_000_000)]));
}

#[test]
fn the_backfill_of_another_session_is_recorded_whole() {
    let (mut send, items) = stream();
    let mut bench = Bench::new(Items::Positioned(items), None);
    send.try_send(Ok(Positioned::Session(Session::new(1, 0)))).expect("it is recorded");
    send.try_send(Ok(taken(Second::micro(100_u32), 1))).expect("it is recorded");
    bench.turn(1_000_000);
    let kept = Session { live_from: 1, resume_from: Some(0), ..resumed(2) };
    send.try_send(Ok(Positioned::Session(kept))).expect("the device kept items of its new session");
    send.try_send(Ok(taken(Second::micro(50_u32), 3))).expect("the newest comes first");
    send.try_send(Ok(earlier(Second::micro(10_u32), 2))).expect("then those before it");
    assert!(!bench.turn(3_000_000), "the lane goes on");
    let mut items = bench.items();
    items.sort();
    assert_eq!(items, [(1_000_000, vec![1]), (2_960_000, vec![2]), (3_000_000, vec![3])]);
}

#[test]
fn a_live_loss_after_a_resume_leaves_room_for_the_backfill() {
    let (mut send, items) = stream();
    let mut bench = Bench::new(Items::Positioned(items), None);
    send.try_send(Ok(Positioned::Session(Session::new(1, 0)))).expect("it is recorded");
    send.try_send(Ok(taken(Second::micro(100_u32), 1))).expect("it is recorded");
    bench.turn(1_000_000);
    send.try_send(Ok(Positioned::Disconnected)).expect("the link went down");
    send.try_send(Ok(resumed_with_backfill())).expect("the device kept items");
    send.try_send(Ok(live_gap())).expect("the first live unit is lost");
    send.try_send(Ok(taken(Second::micro(2_100_u32), 4))).expect("the newest comes first");
    bench.turn(3_000_000);
    send.try_send(Ok(earlier(Second::micro(600_u32), 2))).expect("then those before it");
    send.try_send(Ok(earlier(Second::micro(1_100_u32), 3))).expect("in order");
    send.try_send(Ok(Positioned::BackfillDone)).expect("it caught up");
    assert!(!bench.turn(3_000_000), "the lane goes on");
    send.try_send(Ok(live_gap())).expect("a unit is lost");
    send.try_send(Ok(taken(Second::micro(3_100_u32), 5))).expect("it is recorded");
    bench.turn(4_000_000);
    let mut items = bench.items();
    items.sort();
    let values: Vec<u8> = items.iter().flat_map(|(_, value)| value.clone()).collect();
    assert_eq!(values, [1, 2, 3, 4, 5], "nothing the device kept is lost: {items:?}");
    assert_eq!(bench.gaps(), [(3_000_001, 4_000_000)], "a later loss is marked as ever");
}

#[test]
fn a_loss_after_the_whole_backfill_is_marked_behind_it() {
    let (mut send, items) = stream();
    let mut bench = Bench::new(Items::Positioned(items), None);
    send.try_send(Ok(Positioned::Session(Session::new(1, 0)))).expect("it is recorded");
    send.try_send(Ok(taken(Second::micro(100_u32), 1))).expect("it is recorded");
    bench.turn(1_000_000);
    send.try_send(Ok(resumed_with_backfill())).expect("the device kept items");
    send.try_send(Ok(live_gap())).expect("the first live unit is lost");
    send.try_send(Ok(earlier(Second::micro(600_u32), 2))).expect("it is recorded");
    send.try_send(Ok(Positioned::BackfillDone)).expect("it came whole");
    bench.turn(1_500_000);
    send.try_send(Ok(taken(Second::micro(2_100_u32), 3))).expect("it is recorded");
    bench.turn(3_000_000);
    assert_eq!(bench.items(), [(1_000_000, vec![1]), (1_500_000, vec![2]), (3_000_000, vec![3])]);
    assert_eq!(bench.gaps(), [(1_500_001, 3_000_000)], "from the last item kept to the first live one");
}

#[test]
fn a_backfill_inside_a_state_s_gap_does_not_end_its_lane() {
    let (mut send, items) = stream();
    let mut bench = Bench::state(Items::Positioned(items));
    send.try_send(Ok(Positioned::Session(Session::new(1, 0)))).expect("it is recorded");
    send.try_send(Ok(taken(Second::micro(100_u32), 1))).expect("it is recorded");
    bench.turn(1_000_000);
    send.try_send(Ok(Positioned::Session(resumed(2)))).expect("the device started anew");
    bench.turn(2_000_000);
    let kept = Session { live_from: 1, resume_from: Some(0), ..Session::new(2, 0) };
    send.try_send(Ok(Positioned::Session(kept))).expect("the link was down once more");
    send.try_send(Ok(taken(Second::micro(1_000_u32), 3))).expect("the newest comes first");
    send.try_send(Ok(earlier(Second::micro(500_u32), 2))).expect("then the one before it");
    assert!(!bench.turn(3_000_000), "the lane goes on");
    send.try_send(Ok(taken(Second::micro(2_000_u32), 4))).expect("it is recorded");
    bench.turn(4_000_000);
    let values: Vec<Vec<u8>> = bench.items().into_iter().map(|(_, value)| value).collect();
    assert_eq!(values, [vec![1], vec![3], vec![4]], "the value inside the gap is left out");
    assert_eq!(bench.gaps(), [(2_000_000, 3_000_000)], "the track says it knows nothing there");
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
        clock: Arc::new(move || Some(*told.lock().expect("no test panics with it"))),
    };
    let mut bench = Bench::new(items, Some(start));
    send.try_send(Ok(taken(Second::milli(1_000_u32), 1))).expect("it is recorded");
    bench.turn(SECOND);

    // The device's clock is 1 ms behind after 10 s. The clock makes up for it by the next reading, 10 s later.
    let read = Tick(10 * SECOND + 1_000_000);
    let clock = ClockFollower::new(start).read(Nanos::new(10_000_000_000), read, read);
    *followed.lock().expect("no test panics with it") = clock.expect("a reading that counts");
    send.try_send(Ok(taken(Second::milli(20_000_u32), 2))).expect("it is recorded");
    bench.turn(20 * SECOND + 2_000_000);
    assert_eq!(bench.items(), [(SECOND, vec![1]), (20 * SECOND + 2_000_000, vec![2])]);
}

#[test]
fn the_delay_of_a_track_counts_from_the_time_of_its_device() {
    // asked for at 0, answered 1 ms later: the device booted with the session
    let clock = DeviceClock::read(Nanos::new(500_000), Tick(0), Tick(1_000_000));
    let (mut send, items) = stream();
    let mut bench = Bench::new(Items::Positioned(items), clock);
    send.try_send(Ok(taken(Second::milli(1_000_u32), 1))).expect("it is recorded");
    let at = SECOND + 3_000_000;
    bench.turn(at);
    let delay = bench.delay(at).expect("an item came");
    let to_pc = delay.to_pc.expect("the device's clock was read");
    assert_eq!((to_pc.median, to_pc.most), (Nanos::new(3_000_000), Nanos::new(3_000_000)));
    assert_eq!(delay.error, Some(Nanos::new(500_000)), "half the way of the reading");
    assert_eq!(delay.behind.median, Nanos::new(3_000_000));
    assert_eq!(delay.to_frame, None, "nothing draws it");

    drop(bench.recorder.take());
    assert!(bench.turn(at), "the recording stopped");
    drop(bench.task);
    assert!(bench.captures.delays().readers().is_empty(), "nobody writes it any more");
}

#[test]
fn the_way_from_a_device_whose_clock_was_not_read_is_not_known() {
    let (mut send, items) = stream();
    let mut bench = Bench::new(Items::Positioned(items), None);
    send.try_send(Ok(taken(Second::milli(1_000_u32), 1))).expect("it is recorded");
    bench.turn(SECOND);
    send.try_send(Ok(taken(Second::milli(1_500_u32), 2))).expect("it is recorded");
    bench.turn(2 * SECOND);
    let delay = bench.delay(2 * SECOND).expect("items came");
    assert_eq!((delay.to_pc, delay.error), (None, None), "the first item stands at its arrival: that tells no way");
    assert_eq!(delay.behind.median, Nanos::new(0));
}
