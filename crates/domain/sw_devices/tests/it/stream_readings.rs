//! The readings of a device's streams (REC-15), against fake devices and a clock the test moves.

use futures_lite::StreamExt as _;
use futures_lite::future::poll_once;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use sw_api::sw_api_types::{RoleOwned, SessionSpan, SessionTime, SourceRefOwned};
use sw_api::sw_session_api::{ChannelReadingOwned, InputScaleOwned, InputState, SourceReadingOwned};
use sw_devices::{Blocked, DeviceStream, InputReadings as _, ReadingClock, ReadingsError, Sent, StreamReadings, device_streams};
use sw_fake_device::{FakeMeter, FakePortwright, PortState, TICKS};
use tokio::sync::watch;
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp};
use wire_weaver::call::{BoxFuture, Error, ItemStream, item_stream};
use wire_weaver::observe::{ObserveMode, ObserveProperty};
use wire_weaver::ww_api::prelude::MaxLen;
use ww_self::ApiBundleOwned;
use ww_si::units::{Ampere, Volt};
use ww_si::{AnyQuantityOwned, Fixed, Micros, Millis, Nanos, SIExprOwned, Unit as _, UnitExpr};

/// The time between two readings in these tests.
const EVERY: Millis<u32> = Millis::new(1_000);

/// A clock that stands until the test moves it.
struct Stepped(watch::Sender<SessionTime>);

impl Stepped {
    fn new() -> Arc<Self> {
        Arc::new(Self(watch::Sender::new(SessionTime::new(Nanos::new(0)))))
    }

    fn pass(&self, time: Millis<i64>) {
        self.0.send_modify(|now| *now = SessionTime::new(Nanos::new(now.raw() + time.get() * 1_000_000)));
    }
}

impl ReadingClock for Stepped {
    fn now(&self) -> SessionTime {
        *self.0.borrow()
    }

    fn sleep_until(&self, at: SessionTime) -> BoxFuture<'static, ()> {
        let mut now = self.0.subscribe();
        Box::pin(async move {
            let reached = now.wait_for(|now| *now >= at).await.is_ok();
            assert!(reached, "the clock lives as long as its readings");
        })
    }
}

/// The readings of the stream called `name` of `device`.
async fn readings_of(device: Arc<dyn ByPath>, name: &str, clock: &Arc<Stepped>) -> StreamReadings {
    let found = device_streams(&*device, &CallContext::local()).await.expect("the fake describes itself");
    let stream = found.streams.into_iter().find(|stream| stream.name == name).expect("the fake has the stream");
    readings(device, found.api, stream, clock)
}

fn readings(device: Arc<dyn ByPath>, api: Arc<ApiBundleOwned>, stream: DeviceStream, clock: &Arc<Stepped>) -> StreamReadings {
    let source = SourceRefOwned {
        role: RoleOwned(MaxLen::new("dut".to_owned()).expect("a short role")),
        path: MaxLen::new(stream.name.clone()).expect("a short path"),
    };
    StreamReadings::new(source, device, api, stream, clock.clone())
}

async fn followed(readings: &StreamReadings) -> ItemStream<SourceReadingOwned> {
    readings.follow(EVERY, false).await.expect("the fake opens its stream")
}

/// Lets the reader take what the device sent; its next reading is not due yet.
async fn takes_what_came(reader: &mut ItemStream<SourceReadingOwned>) {
    let early = poll_once(reader.next()).await;
    assert!(early.is_none(), "no reading is due yet: {early:?}");
}

/// The reader's next reading, which is there without a wait.
async fn due(reader: &mut ItemStream<SourceReadingOwned>) -> SourceReadingOwned {
    let next = poll_once(reader.next()).await.expect("a reading is due");
    next.expect("the readings go on").expect("a reading is no error")
}

/// The lowest, highest, average and held value of the reading's one channel, all in `unit`.
fn values(reading: &SourceReadingOwned, unit: &'static UnitExpr) -> [f64; 4] {
    let [ChannelReadingOwned::Value { lowest, highest, average, held, .. }] = reading.channels.as_slice() else {
        panic!("one channel with a value: {reading:?}");
    };
    [lowest, highest, average, held].map(|quantity: &AnyQuantityOwned| {
        assert_eq!(quantity.unit, SIExprOwned::from(unit), "the value has the unit of its type");
        quantity.prefix.scale_f64(quantity.value.to_f64())
    })
}

fn assert_values(reading: &SourceReadingOwned, unit: &'static UnitExpr, expected: [f64; 4]) {
    let told = values(reading, unit);
    let close = told.iter().zip(expected).all(|(told, expected)| (told - expected).abs() < 1e-9);
    assert!(close, "lowest, highest, average, held: {told:?}, not {expected:?}");
}

fn observers(meter: &FakeMeter) -> usize {
    meter.rails()[0].voltage_observers()
}

#[tokio::test]
async fn a_stream_is_opened_once_for_two_readers_and_closed_after_the_last() {
    let (meter, clock) = (Arc::new(FakeMeter::new()), Stepped::new());
    let readings = readings_of(meter.clone(), "rail[0].voltage", &clock).await;
    assert_eq!(observers(&meter), 0, "nobody follows yet");

    let first = followed(&readings).await;
    let mut second = followed(&readings).await;
    assert_eq!(observers(&meter), 1, "both read one stream");
    assert_eq!(readings.info().await.expect("known").state, InputState::Listening, "it is followed");

    drop(first);
    assert_eq!(observers(&meter), 1, "the second still follows");
    meter.rails()[0].set_voltage(Fixed::new(3_300));
    takes_what_came(&mut second).await;
    clock.pass(Millis::new(1_000));
    let [_, highest, ..] = values(&due(&mut second).await, Volt::EXPR);
    assert!((highest - 3.3).abs() < 1e-9, "the reader that stays is still fed: {highest}");

    drop(second);
    assert_eq!(observers(&meter), 0, "the last one closed it");
    assert_eq!(readings.info().await.expect("known").state, InputState::Closed, "nobody follows");

    let _again = followed(&readings).await;
    assert_eq!(observers(&meter), 1, "one who comes later opens it again");
}

#[tokio::test]
async fn a_call_that_is_dropped_while_the_stream_opens_leaves_nothing_open() {
    struct Slow;
    impl ByPath for Slow {
        fn api(&self) -> Option<Arc<ApiBundleOwned>> {
            None
        }

        fn request<'a>(&'a self, _cx: &'a CallContext, _path: &'a [u32], _op: PathOp) -> BoxFuture<'a, Result<PathAnswer, Error>> {
            Box::pin(core::future::pending())
        }
    }
    let meter = FakeMeter::new();
    let found = device_streams(&meter, &CallContext::local()).await.expect("the fake describes itself");
    let stream = found.streams.into_iter().next().expect("a stream");
    let readings = readings(Arc::new(Slow), found.api, stream, &Stepped::new());

    assert!(poll_once(readings.follow(EVERY, false)).await.is_none(), "the device does not answer");
    assert_eq!(readings.info().await.expect("known").state, InputState::Closed, "the reader left");
}

#[tokio::test]
async fn a_reading_tells_the_lowest_highest_and_average_value_since_the_one_before() {
    let (meter, clock) = (Arc::new(FakeMeter::new()), Stepped::new());
    let rail = &meter.rails()[0];
    rail.set_voltage(Fixed::new(5_000));
    let readings = readings_of(meter.clone(), "rail[0].voltage", &clock).await;
    assert_eq!(readings.info().await.expect("known").scale, InputScaleOwned::Open, "the device tells no ends");
    let mut reader = followed(&readings).await;

    clock.pass(Millis::new(750));
    rail.set_voltage(Fixed::new(5_400));
    takes_what_came(&mut reader).await;
    clock.pass(Millis::new(250));
    let reading = due(&mut reader).await;
    assert_eq!(reading.state, InputState::Listening, "it is read for its level alone");
    assert_eq!(reading.over, SessionSpan::new(1_000_000_000), "the time since it was opened");
    // 5 V for three quarters of the time, 5.4 V for the last quarter.
    assert_values(&reading, Volt::EXPR, [5.0, 5.4, 5.1, 5.4]);

    clock.pass(Millis::new(500));
    rail.set_voltage(Fixed::new(3_400));
    takes_what_came(&mut reader).await;
    clock.pass(Millis::new(500));
    assert_values(&due(&mut reader).await, Volt::EXPR, [3.4, 5.4, 4.4, 5.4]);

    clock.pass(Millis::new(1_000));
    // Nothing changed: the value holds, and so does the peak.
    assert_values(&due(&mut reader).await, Volt::EXPR, [3.4, 3.4, 3.4, 5.4]);

    clock.pass(Millis::new(4_000));
    assert_values(&due(&mut reader).await, Volt::EXPR, [3.4, 3.4, 3.4, 3.4]);
    takes_what_came(&mut reader).await;
}

#[tokio::test]
async fn one_who_follows_later_starts_from_the_value_now() {
    let (meter, clock) = (Arc::new(FakeMeter::new()), Stepped::new());
    meter.rails()[0].set_voltage(Fixed::new(5_000));
    let readings = readings_of(meter.clone(), "rail[0].voltage", &clock).await;
    let _first = followed(&readings).await;
    let mut second = followed(&readings).await;
    clock.pass(Millis::new(1_000));
    assert_values(&due(&mut second).await, Volt::EXPR, [5.0; 4]);
}

#[tokio::test]
async fn samples_each_count_the_same_in_an_average() {
    let (portwright, clock) = (Arc::new(FakePortwright::new()), Stepped::new());
    let readings = readings_of(portwright.clone(), "plug.current", &clock).await;
    let mut reader = followed(&readings).await;
    for milliamperes in [100, 200, 600] {
        portwright.plug().measure(Fixed::new(milliamperes));
    }
    takes_what_came(&mut reader).await;
    clock.pass(Millis::new(1_000));
    assert_values(&due(&mut reader).await, Ampere::EXPR, [0.1, 0.6, 0.3, 0.6]);
}

/// The items of a reading of a bus.
fn items(reading: &SourceReadingOwned) -> u64 {
    let [ChannelReadingOwned::Items { items }] = reading.channels.as_slice() else {
        panic!("a count of items: {reading:?}");
    };
    items.get()
}

#[tokio::test]
async fn a_stream_of_items_tells_how_many_came_and_over_what_time() {
    let (portwright, clock) = (Arc::new(FakePortwright::new()), Stepped::new());
    let readings = readings_of(portwright.clone(), "plug.port", &clock).await;
    assert_eq!(readings.info().await.expect("known").scale, InputScaleOwned::Items, "its items are no numbers");
    let mut reader = followed(&readings).await;
    for _ in 0..4 {
        portwright.plug().bring(PortState::Detached);
    }
    takes_what_came(&mut reader).await;
    clock.pass(Millis::new(2_000));
    let reading = due(&mut reader).await;
    assert_eq!((items(&reading), reading.over), (4, SessionSpan::new(2_000_000_000)), "two items a second");
    clock.pass(Millis::new(1_000));
    assert_eq!(items(&due(&mut reader).await), 0, "none came since");
}

#[tokio::test]
async fn a_stream_that_ends_tells_its_last_items_and_then_that_it_is_absent() {
    let clock = Stepped::new();
    let readings = readings_of(Arc::new(FakePortwright::new()), "ticks", &clock).await;
    let mut reader = followed(&readings).await;
    assert_eq!(items(&due(&mut reader).await), u64::from(TICKS), "what came before the end");
    let last = due(&mut reader).await;
    assert_eq!((last.state, last.channels.len()), (InputState::Absent, 0), "nothing is read any more");
    assert!(reader.next().await.is_none(), "the readings end with the stream");
}

/// The meter's first voltage, observed as a recording does.
async fn recorded_voltage(meter: &FakeMeter, stream: &DeviceStream) -> ItemStream<wire_weaver::observe::Observed> {
    let (index, level) = stream.path.split_last().expect("a property's path names it");
    let mode = ObserveMode::OnChange { min: Micros::new(0) };
    let asked = PathOp::Observe(vec![ObserveProperty { index: *index, mode }]);
    let answer = meter.request(&CallContext::local(), level, asked).await.expect("the fake answers");
    answer.into_observation().expect("an observation").updates
}

#[tokio::test]
async fn a_recording_feeds_the_readings_so_the_device_streams_once() {
    let (meter, clock) = (Arc::new(FakeMeter::new()), Stepped::new());
    meter.rails()[0].set_voltage(Fixed::new(5_000));
    let found = device_streams(&*meter, &CallContext::local()).await.expect("the fake describes itself");
    let stream = found
        .streams
        .into_iter()
        .find(|stream| stream.name == "rail[0].voltage")
        .expect("the rail's voltage");
    let readings = readings(meter.clone(), found.api, stream.clone(), &clock);
    let mut reader = followed(&readings).await;

    let tap = readings.recorded();
    assert_eq!(observers(&meter), 0, "the readings closed theirs");
    let mut recording = tap.through(recorded_voltage(&meter, &stream).await, Sent::Changes);
    takes_what_came(&mut reader).await;
    assert_eq!(observers(&meter), 1, "the recording's alone is open");

    meter.rails()[0].set_voltage(Fixed::new(6_000));
    while poll_once(recording.next()).await.flatten().is_some() {}
    clock.pass(Millis::new(1_000));
    let [_, highest, ..] = values(&due(&mut reader).await, Volt::EXPR);
    assert!((highest - 6.0).abs() < 1e-9, "the recording's items count in the reading: {highest}");

    drop(recording);
    takes_what_came(&mut reader).await;
    assert_eq!(observers(&meter), 1, "the reading goes on with a stream of its own");
    drop(reader);
    assert_eq!(observers(&meter), 0, "and closes it");
}

#[tokio::test]
async fn one_who_follows_after_a_recording_starts_from_the_value_now() {
    let (meter, clock) = (Arc::new(FakeMeter::new()), Stepped::new());
    meter.rails()[0].set_voltage(Fixed::new(9_000));
    let found = device_streams(&*meter, &CallContext::local()).await.expect("the fake describes itself");
    let mut streams = found.streams.into_iter();
    let stream = streams.find(|stream| stream.name == "rail[0].voltage").expect("the rail's voltage");
    let readings = readings(meter.clone(), found.api, stream.clone(), &clock);

    let mut recording = readings.recorded().through(recorded_voltage(&meter, &stream).await, Sent::Changes);
    while poll_once(recording.next()).await.flatten().is_some() {}
    drop(recording);
    meter.rails()[0].set_voltage(Fixed::new(5_000));

    let mut reader = followed(&readings).await;
    clock.pass(Millis::new(1_000));
    assert_values(&due(&mut reader).await, Volt::EXPR, [5.0; 4]);
}

/// A meter that answers nothing more once it `refuses`.
struct Refusing {
    meter: FakeMeter,
    refuses: AtomicBool,
}

impl ByPath for Refusing {
    fn api(&self) -> Option<Arc<ApiBundleOwned>> {
        self.meter.api()
    }

    fn request<'a>(&'a self, cx: &'a CallContext, path: &'a [u32], op: PathOp) -> BoxFuture<'a, Result<PathAnswer, Error>> {
        if self.refuses.load(Ordering::Relaxed) {
            return Box::pin(core::future::ready(Err(Error::internal("the rail is busy"))));
        }
        self.meter.request(cx, path, op)
    }
}

#[tokio::test]
async fn a_stream_that_does_not_open_again_after_a_recording_says_why() {
    let device = Arc::new(Refusing { meter: FakeMeter::new(), refuses: AtomicBool::new(false) });
    let readings = readings_of(device.clone(), "rail[0].voltage", &Stepped::new()).await;
    let mut reader = followed(&readings).await;
    let tap = readings.recorded();
    device.refuses.store(true, Ordering::Relaxed);
    drop(tap);

    assert_eq!(due(&mut reader).await.channels.len(), 1, "what came before it first");
    let last = poll_once(reader.next()).await.expect("it is told at once").expect("the readings say why");
    let why = last.expect_err("the device refused").to_string();
    assert!(why.contains("the rail is busy"), "{why}");
    assert!(reader.next().await.is_none(), "nothing follows");
    assert_eq!(readings.info().await.expect("known").state, InputState::Closed, "nobody listens any more");
}

#[tokio::test]
async fn a_recording_passes_its_items_on_as_they_are() {
    let clock = Stepped::new();
    let readings = readings_of(Arc::new(FakePortwright::new()), "plug.port", &clock).await;
    let sent = vec![vec![1_u8], vec![2, 3]];
    let items = item_stream(futures_lite::stream::iter(sent.clone().into_iter().map(Ok)));
    let passed: Vec<_> = readings.recorded().through(items, Sent::Samples).collect().await;
    let passed: Vec<Vec<u8>> = passed.into_iter().map(|item| item.expect("no error was sent")).collect();
    assert_eq!(passed, sent, "a recording keeps every byte");
}

#[tokio::test]
async fn a_stream_that_opens_only_with_arguments_is_not_read() {
    let (portwright, clock) = (Arc::new(FakePortwright::new()), Stepped::new());
    let found = device_streams(&*portwright, &CallContext::local()).await.expect("the fake describes itself");
    let blocked = found
        .streams
        .into_iter()
        .find(|stream| stream.blocked == Some(Blocked::Arguments))
        .expect("a blocked one");
    let readings = readings(portwright, found.api, blocked, &clock);
    let refused = readings.follow(EVERY, false).await.err();
    assert!(matches!(refused, Some(ReadingsError::NotOffered)), "{refused:?}");
}

#[tokio::test]
async fn a_device_that_refuses_says_why() {
    let (meter, clock) = (Arc::new(FakeMeter::new()), Stepped::new());
    let found = device_streams(&*meter, &CallContext::local()).await.expect("the fake describes itself");
    let mut stream = found
        .streams
        .into_iter()
        .find(|stream| stream.name == "rail[0].voltage")
        .expect("the rail's voltage");
    // A rail the meter does not have.
    stream.path[1] = 200;
    let readings = readings(meter, found.api, stream, &clock);
    let refused = readings.follow(EVERY, false).await.err();
    assert!(matches!(refused, Some(ReadingsError::Device(_))), "{refused:?}");
    assert_eq!(readings.info().await.expect("known").state, InputState::Closed, "nothing stays open");
}
