//! `capture.record` of observed properties: values as series and states, the samples of a batched one at the device's
//! times, and the gaps where updates were missed or the link was down.

use crate::Bench;
use crate::record::{Items, TURNS_MAX, gaps, record, recorded, sources, tracks};
use portwright_api::VbusState;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use sw_api::Scopewright as _;
use sw_api_types::{SessionTime, TapeRun};
use sw_capture_api::{Capture as _, CaptureState, RecordOntoOwned, RecordSpecOwned, ValueAtOwned, ValuesQueryOwned};
use sw_fake_device::{FakeMeter, Supply};
use sw_mock_portwright::{MockPortwright, WAIT_MAX};
use sw_session_api::{SOURCES_MAX, SourceKind};
use tokio::sync::mpsc;
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp};
use wire_weaver::call::{BoxFuture, Error, ItemStream};
use wire_weaver::observe::{Observation, ObserveEnd, ObserveMode, ObserveProperty, ObserveRefusal, ObserveRefused, Observed};
use wire_weaver::slot::MountBackend;
use wire_weaver::ww_api::mount::MountPresenceOwned;
use ww_api::prelude::{DeserializeShrinkWrapOwned as _, MaxLen, SerializeShrinkWrapOwned as _, UNib32};
use ww_self::ApiBundleOwned;
use ww_si::prefix::Milli;
use ww_si::units::{Ampere, Volt};
use ww_si::{Fixed, Millis, Nanos, Second};

type MilliAmpere = Fixed<Ampere, Milli, i32>;
type MilliVolt = Fixed<Volt, Milli, u32>;

/// A recording of the properties of `m0` at `paths`.
fn of_m0(paths: &[&str]) -> RecordSpecOwned {
    RecordSpecOwned {
        sources: Some(sources("m0", paths)),
        onto: RecordOntoOwned::Gathering,
    }
}

/// A bench whose `m0` is a meter.
fn metered() -> (Bench, Arc<FakeMeter>) {
    let (bench, meter) = (Bench::new(), Arc::new(FakeMeter::new()));
    bench.commands.mount("m0", meter.clone()).expect("m0 is a role");
    (bench, meter)
}

/// The meter as a device that samples: a test scripts what observing any property gives.
struct Scripted {
    inner: FakeMeter,
    updates: Mutex<Option<mpsc::UnboundedReceiver<Result<Observed, Error>>>>,
    /// The levels asked for with what was asked of them.
    asked: Mutex<Vec<(Vec<u32>, Vec<ObserveProperty>)>>,
}

impl Scripted {
    fn new() -> (Arc<Self>, mpsc::UnboundedSender<Result<Observed, Error>>) {
        let (send, updates) = mpsc::unbounded_channel();
        let scripted = Self {
            inner: FakeMeter::new(),
            updates: Mutex::new(Some(updates)),
            asked: Mutex::default(),
        };
        (Arc::new(scripted), send)
    }
}

impl ByPath for Scripted {
    fn api(&self) -> Option<Arc<ApiBundleOwned>> {
        self.inner.api()
    }

    fn request<'a>(&'a self, cx: &'a CallContext, path: &'a [u32], op: PathOp) -> BoxFuture<'a, Result<PathAnswer, Error>> {
        let PathOp::Observe(properties) = op else {
            return self.inner.request(cx, path, op);
        };
        self.asked.lock().expect("not poisoned").push((path.to_vec(), properties.clone()));
        let updates = self.updates.lock().expect("not poisoned").take().expect("observed once");
        let updates: ItemStream<Observed> = Box::pin(futures_lite::stream::unfold(updates, |mut updates| async move {
            updates.recv().await.map(|update| (update, updates))
        }));
        let observation = Observation { granted: properties, refused: Vec::new(), updates };
        Box::pin(async move { Ok(PathAnswer::Observed(observation)) })
    }
}

impl MountBackend for Scripted {
    fn presence(&self) -> MountPresenceOwned {
        self.inner.presence()
    }

    fn presence_changes(&self) -> ItemStream<MountPresenceOwned> {
        self.inner.presence_changes()
    }
}

/// A sample of `current`, taken at `t` on the device's clock when it says so.
fn sample(t: Option<Second>, current: MilliAmpere) -> Result<Observed, Error> {
    let value = current.to_ww_bytes_owned().expect("a number encodes");
    Ok(Observed::Value { index: 1, t, value })
}

fn milliamperes(item: &[u8]) -> i32 {
    MilliAmpere::from_ww_bytes_owned(item).expect("a current").get()
}

#[tokio::test(start_paused = true)]
async fn a_number_and_a_state_are_recorded_as_they_change() {
    let (bench, meter) = metered();
    let tape = record(&bench, of_m0(&["rail[1].voltage", "supply"])).await.expect("properties record");
    recorded(&bench, tape, 2).await;
    tokio::time::advance(Duration::from_millis(5)).await;
    meter.rails()[1].set_voltage(Fixed::new(5_000));
    recorded(&bench, tape, 3).await;
    tokio::time::advance(Duration::from_millis(5)).await;
    meter.set_supply(Supply::Jack);
    let mut tracks = recorded(&bench, tape, 4).await;
    tracks.sort_by_key(|track| track[1].0);

    let volts: Vec<_> = tracks[0]
        .iter()
        .map(|(at, item)| (*at, MilliVolt::from_ww_bytes_owned(item).expect("a voltage").get()))
        .collect();
    assert_eq!(volts, [(0, 0), (5_000_000, 5_000)], "the value now, then each change");
    let supply: Vec<_> = tracks[1]
        .iter()
        .map(|(at, item)| (*at, Supply::from_ww_bytes_owned(item).expect("a supply")))
        .collect();
    assert_eq!(supply, [(0, Supply::Host), (10_000_000, Supply::Jack)]);
}

#[tokio::test(start_paused = true)]
async fn a_batched_property_falls_back_to_its_changes() {
    let (bench, meter) = metered();
    let tape = record(&bench, of_m0(&["rail[0].current"])).await.expect("a device without samples gives changes");
    recorded(&bench, tape, 1).await;
    meter.rails()[0].set_current(Fixed::new(120));
    let tracks = recorded(&bench, tape, 2).await;
    assert_eq!(milliamperes(&tracks[0][1].1), 120);
}

#[tokio::test(start_paused = true)]
async fn a_stop_ends_the_observation() {
    let (bench, meter) = metered();
    record(&bench, of_m0(&["rail[0].voltage"])).await.expect("it records");
    assert_eq!(meter.rails()[0].voltage_observers(), 1);
    bench.served.capture().stop(&Bench::person(), None).await.expect("it records");
    for _ in 0..TURNS_MAX {
        if meter.rails()[0].voltage_observers() == 0 {
            return;
        }
        tokio::task::yield_now().await;
    }
    panic!("the voltage is still observed after the recording stopped");
}

#[tokio::test(start_paused = true)]
async fn samples_stand_at_their_device_times() {
    let (bench, (meter, send)) = (Bench::new(), Scripted::new());
    bench.commands.mount("m0", meter.clone()).expect("m0 is a role");
    let tape = record(&bench, of_m0(&["rail[1].current"])).await.expect("a batched property records");
    let asked = meter.asked.lock().expect("not poisoned").clone();
    let [(level, properties)] = &asked[..] else {
        panic!("asked once: {asked:?}")
    };
    assert_eq!((level.as_slice(), properties[0].index), (&[0, 1][..], 1), "the property by its index in its level");
    assert!(matches!(properties[0].mode, ObserveMode::Samples { every, .. } if every.get() == 0), "every sample");

    tokio::time::advance(Duration::from_millis(5)).await;
    let batch = [
        sample(None, Fixed::new(9)),
        sample(Some(Second::micro(100_000_u32)), Fixed::new(1)),
        sample(Some(Second::micro(100_250_u32)), Fixed::new(2)),
        sample(Some(Second::micro(100_500_u32)), Fixed::new(3)),
    ];
    batch.into_iter().for_each(|item| send.send(item).expect("it is observed"));
    let tracks = recorded(&bench, tape, 3).await;
    let seen: Vec<_> = tracks[0].iter().map(|(at, item)| (*at, milliamperes(item))).collect();
    assert_eq!(
        seen,
        [(5_000_000, 1), (5_250_000, 2), (5_500_000, 3)],
        "each at the device's time; the value now, without a time, is older than the samples"
    );
}

#[tokio::test(start_paused = true)]
async fn missed_updates_and_a_lost_link_leave_a_gap() {
    for lost in [
        vec![Observed::Missed { updates: 4 }],
        vec![Observed::Disconnected, Observed::Resumed],
    ] {
        let (bench, (meter, send)) = (Bench::new(), Scripted::new());
        bench.commands.mount("m0", meter).expect("m0 is a role");
        let tape = record(&bench, of_m0(&["rail[0].current"])).await.expect("it records");
        send.send(sample(Some(Second::micro(100_000_u32)), Fixed::new(1))).expect("it is observed");
        recorded(&bench, tape, 1).await;

        tokio::time::advance(Duration::from_millis(50)).await;
        lost.iter().for_each(|lost| send.send(Ok(lost.clone())).expect("it is observed"));
        send.send(sample(Some(Second::micro(150_000_u32)), Fixed::new(2))).expect("it is observed");
        recorded(&bench, tape, 2).await;
        assert_eq!(
            gaps(&bench, tape),
            [[(1, 50_000_000)]],
            "from just after the last value to the next, after {lost:?}"
        );
        send.send(Ok(Observed::Ended(ObserveEnd::DeviceGone))).expect("it is observed");
    }
}

#[tokio::test(start_paused = true)]
async fn no_value_is_told_while_the_link_was_down() {
    let (bench, (meter, send)) = (Bench::new(), Scripted::new());
    bench.commands.mount("m0", meter).expect("m0 is a role");
    let tape = record(&bench, of_m0(&["rail[0].current"])).await.expect("it records");
    send.send(sample(Some(Second::micro(100_000_u32)), Fixed::new(1))).expect("it is observed");
    recorded(&bench, tape, 1).await;
    tokio::time::advance(Duration::from_millis(50)).await;
    for lost in [Observed::Disconnected, Observed::Resumed] {
        send.send(Ok(lost)).expect("it is observed");
    }
    send.send(sample(Some(Second::micro(150_000_u32)), Fixed::new(2))).expect("it is observed");
    recorded(&bench, tape, 2).await;

    let ms = |at: i64| SessionTime::new(Nanos::new(at * 1_000_000));
    let mut told = Vec::new();
    for at in [0, 25, 50] {
        let query = ValuesQueryOwned { tracks: MaxLen::default(), at: ms(at), after: None, limit: 10 };
        let page = bench.served.capture().values_at(&Bench::agent(), query).await.expect("readable");
        let [value] = page.values.as_slice() else {
            panic!("one track: {page:?}")
        };
        told.push(match &value.value {
            ValueAtOwned::Held(held) => held.line.to_string(),
            ValueAtOwned::Gap { from, to } => format!("nothing from {} to {:?} ns", from.raw(), to.map(SessionTime::raw)),
            other => panic!("neither a value nor a gap: {other:?}"),
        });
    }
    assert_eq!(told, ["1 mA", "nothing from 1 to Some(50000000) ns", "2 mA"]);
}

/// The tracks of the run `tape` once they hold `count` items together, which come from the thread of the mock dongle.
async fn until_recorded(bench: &Bench, tape: TapeRun, count: usize) -> Vec<Items> {
    let held = async {
        loop {
            let tracks = tracks(bench, tape);
            if tracks.iter().map(Vec::len).sum::<usize>() >= count {
                return tracks;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::time::timeout(WAIT_MAX.into(), held).await.expect("the recorder writes what the dongle sent")
}

/// Portwright declares `plug.cc` and its firmware does not serve it: the recording goes on, with no value for it.
#[tokio::test]
async fn a_property_the_firmware_does_not_serve_ends_no_recording() {
    let (bench, mock) = (Bench::new(), MockPortwright::start_unserved("plug.cc"));
    bench.commands.mount("m0", mock.api()).expect("m0 is a role");
    let tape = record(&bench, of_m0(&["plug.cc", "plug.vbus"])).await.expect("both open");
    until_recorded(&bench, tape, 1).await;
    for (state, count) in [(VbusState::On, 2), (VbusState::Off, 3)] {
        mock.with(move |dongle| dongle.plug_vbus = state);
        let tracks = until_recorded(&bench, tape, count).await;
        assert!(tracks.iter().any(Vec::is_empty), "nothing stands for plug.cc: {tracks:?}");
    }
    let state = bench.served.capture().state(&Bench::person()).await.expect("readable");
    assert!(matches!(state, CaptureState::Recording { .. }), "{state:?}");

    // alone it has nothing to write, and its recording goes on as well until a person stops it
    bench.served.capture().stop(&Bench::person(), None).await.expect("it records");
    record(&bench, of_m0(&["plug.cc"])).await.expect("it opens");
    mock.advance(Millis::new(100));
    settle().await;
    bench.served.capture().stop(&Bench::person(), None).await.expect("it still records");
}

/// A device that refuses to have a property observed ends the call that names it, with its reason.
#[tokio::test(start_paused = true)]
async fn a_refused_property_does_not_record() {
    struct Refusing(FakeMeter);
    impl ByPath for Refusing {
        fn api(&self) -> Option<Arc<ApiBundleOwned>> {
            self.0.api()
        }

        fn request<'a>(&'a self, cx: &'a CallContext, path: &'a [u32], op: PathOp) -> BoxFuture<'a, Result<PathAnswer, Error>> {
            let PathOp::Observe(properties) = op else {
                return self.0.request(cx, path, op);
            };
            let refused = properties.iter().map(|p| ObserveRefused { index: p.index, reason: ObserveRefusal::NotObservable });
            let (granted, refused) = (Vec::new(), refused.collect());
            let observation = Observation {
                granted,
                refused,
                updates: Box::pin(futures_lite::stream::empty()),
            };
            Box::pin(async move { Ok(PathAnswer::Observed(observation)) })
        }
    }
    impl MountBackend for Refusing {
        fn presence(&self) -> MountPresenceOwned {
            self.0.presence()
        }

        fn presence_changes(&self) -> ItemStream<MountPresenceOwned> {
            self.0.presence_changes()
        }
    }
    let bench = Bench::new();
    bench.commands.mount("m0", Arc::new(Refusing(FakeMeter::new()))).expect("m0 is a role");
    let error = record(&bench, of_m0(&["supply"])).await.expect_err("nothing to record");
    assert!(error.to_string().contains("the device does not let it be observed"), "{error}");
}

#[tokio::test(start_paused = true)]
async fn properties_are_sources_that_record_only_by_name() {
    let (bench, meter) = metered();
    let listed: Vec<_> = crate::sources::sources(&bench).await;
    let seen: Vec<_> = listed
        .iter()
        .filter(|s| s.source.role.0.as_str() == "m0")
        .map(|s| (s.source.path.as_str(), s.kind))
        .collect();
    let expected = [
        ("rail[0].voltage", SourceKind::Meter),
        ("rail[0].current", SourceKind::Meter),
        ("rail[1].voltage", SourceKind::Meter),
        ("rail[1].current", SourceKind::Meter),
        ("supply", SourceKind::Property),
        ("limits", SourceKind::Property),
    ];
    assert_eq!(seen, expected);

    let everything = RecordSpecOwned { sources: None, onto: RecordOntoOwned::Gathering };
    record(&bench, everything).await.expect("pw0 has streams");
    assert_eq!(meter.rails()[0].voltage_observers(), 0, "recording everything takes the streams alone");
}

/// A device that grants samples and gives its values no time has them recorded as they arrive.
#[tokio::test(start_paused = true)]
async fn samples_without_a_time_stand_at_their_arrival() {
    let (bench, (meter, send)) = (Bench::new(), Scripted::new());
    bench.commands.mount("m0", meter).expect("m0 is a role");
    let tape = record(&bench, of_m0(&["rail[0].current"])).await.expect("it records");
    for current in 1..=3 {
        tokio::time::advance(Duration::from_millis(5)).await;
        send.send(sample(None, Fixed::new(current))).expect("it is observed");
        settle().await;
    }
    let tracks = recorded(&bench, tape, 3).await;
    let seen: Vec<_> = tracks[0].iter().map(|(at, item)| (*at, milliamperes(item))).collect();
    assert_eq!(seen, [(5_000_000, 1), (10_000_000, 2), (15_000_000, 3)]);
}

/// The one value of a property that gave no other is recorded by the stop.
#[tokio::test(start_paused = true)]
async fn a_lone_value_without_a_time_is_kept_at_the_stop() {
    let (bench, (meter, send)) = (Bench::new(), Scripted::new());
    bench.commands.mount("m0", meter).expect("m0 is a role");
    let tape = record(&bench, of_m0(&["rail[0].current"])).await.expect("it records");
    tokio::time::advance(Duration::from_millis(5)).await;
    send.send(sample(None, Fixed::new(7))).expect("it is observed");
    settle().await;
    tokio::time::advance(Duration::from_millis(5)).await;
    bench.served.capture().stop(&Bench::person(), None).await.expect("it records");
    let tracks = recorded(&bench, tape, 1).await;
    assert_eq!((tracks[0][0].0, milliamperes(&tracks[0][0].1)), (5_000_000, 7), "at its arrival");
}

/// Lets the recorder take what was sent.
async fn settle() {
    for _ in 0..TURNS_MAX {
        tokio::task::yield_now().await;
    }
}

/// More properties than a session lists hide no stream of any device.
#[tokio::test(start_paused = true)]
async fn too_many_properties_leave_every_stream_listed() {
    struct Wide(FakeMeter, Arc<ApiBundleOwned>);
    impl ByPath for Wide {
        fn api(&self) -> Option<Arc<ApiBundleOwned>> {
            Some(self.1.clone())
        }

        fn request<'a>(&'a self, cx: &'a CallContext, path: &'a [u32], op: PathOp) -> BoxFuture<'a, Result<PathAnswer, Error>> {
            self.0.request(cx, path, op)
        }
    }
    impl MountBackend for Wide {
        fn presence(&self) -> MountPresenceOwned {
            self.0.presence()
        }

        fn presence_changes(&self) -> ItemStream<MountPresenceOwned> {
            self.0.presence_changes()
        }
    }
    let bench = Bench::new();
    let streams = crate::sources::sources(&bench).await;
    let meter = FakeMeter::new();
    let mut api = (*meter.api().expect("the fake describes itself")).clone();
    let supply = api.root.items.iter().find(|item| item.ident == "supply").expect("the meter's supply").clone();
    for n in 0..SOURCES_MAX as u32 {
        let mut property = supply.clone();
        property.id = UNib32(1_000 + n);
        property.ident = format!("supply_{n}");
        api.root.items.push(property);
    }
    bench.commands.mount("m0", Arc::new(Wide(meter, Arc::new(api)))).expect("m0 is a role");
    let listed = crate::sources::sources(&bench).await;
    assert_eq!(listed.len(), SOURCES_MAX);
    let others: Vec<_> = listed.into_iter().filter(|s| s.source.role.0.as_str() != "m0").collect();
    assert_eq!(others, streams);
}
