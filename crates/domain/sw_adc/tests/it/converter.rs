//! The channels of the converter as a recording takes them.

use futures_lite::future::block_on;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use sw_adc::{Converter, PERIOD, Timer};
use sw_mock_portwright::MockPortwright;
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathOp, decode};
use wire_weaver::call::BoxFuture;
use wire_weaver::observe::{Observation, ObserveMode, ObserveProperty, ObserveRefusal, Observed};
use ww_adc::{AdcError, NumericValue, Reading, Second};
use ww_si::prefix::Micro;
use ww_si::units::Volt;
use ww_si::{Fixed, Micros, Nanos};

/// A clock that stands still but for the sleeps: each is over at once, at its time.
#[derive(Default)]
struct Sleeps {
    now: AtomicI64,
    until: Mutex<Vec<i64>>,
}

impl Timer for Sleeps {
    fn now(&self) -> Nanos<i64> {
        Nanos::new(self.now.load(Ordering::Relaxed))
    }

    fn sleep_until(&self, at: Nanos<i64>) -> BoxFuture<'static, ()> {
        self.now.store(at.get(), Ordering::Relaxed);
        self.until.lock().expect("no test panics here").push(at.get());
        Box::pin(core::future::ready(()))
    }
}

/// The mock's channels, in its order; each is measured in the property of its unit.
const VDDA: [u32; 2] = [0, 2];
const SBU1: [u32; 2] = [0, 6];
const VOLTAGE: u32 = 0;

fn converter(mock: &MockPortwright, timer: Arc<Sleeps>) -> Converter {
    let device: Arc<dyn ByPath> = mock.api();
    let api = device.api().expect("the mock describes itself");
    let found = block_on(Converter::of(device, &api, &CallContext::local(), timer)).expect("the converter answers");
    found.expect("the dongle has a converter")
}

fn observe(converter: &Converter, level: &[u32], index: u32, mode: ObserveMode) -> Observation {
    let asked = PathOp::Observe(vec![ObserveProperty { index, mode }]);
    let answer = block_on(converter.request(&CallContext::local(), level, asked)).expect("a channel is observed");
    answer.into_observation().expect("an observation")
}

/// The voltage of `update` in microvolts; `None` for one that has no value.
fn microvolts(update: &Observed) -> Option<i64> {
    let Observed::Value { index: VOLTAGE, value, .. } = update else {
        return None;
    };
    Some(decode::<Fixed<Volt, Micro, i64>>(value).expect("a voltage").get())
}

#[test]
fn every_channel_is_a_source_named_as_the_converter_names_it() {
    let mock = MockPortwright::start();
    let converter = converter(&mock, Arc::default());
    let streams = converter.streams();
    let listed: Vec<_> = streams.iter().map(|stream| (stream.name.as_str(), stream.path.as_slice())).collect();
    let expected: [(&str, &[u32]); 9] = [
        ("adc.vbus_in", &[0, 0, 0]),
        ("adc.current", &[0, 1, 1]),
        ("adc.vdda", &[0, 2, 0]),
        ("adc.temperature", &[0, 3, 2]),
        ("adc.button", &[0, 4, 0]),
        ("adc.h0", &[0, 5, 0]),
        ("adc.sbu1", &[0, 6, 0]),
        ("adc.sbu2", &[0, 7, 0]),
        ("adc.vbus_plug", &[0, 8, 0]),
    ];
    assert_eq!(listed, expected);
    assert_eq!(converter.left_out().get(), 0);
    assert!(streams.iter().all(|stream| stream.series), "each is a track of numbers: {streams:?}");
}

#[test]
fn a_channel_is_read_at_the_rate_asked_for() {
    let mock = MockPortwright::start();
    let timer = Arc::new(Sleeps::default());
    let converter = converter(&mock, timer.clone());
    let every = Micros::new(20_000);
    let mut observed = observe(&converter, &VDDA, VOLTAGE, ObserveMode::Periodic { every });
    assert_eq!(observed.granted, [ObserveProperty { index: VOLTAGE, mode: ObserveMode::Periodic { every } }]);

    let first = mock.next(&mut observed.updates);
    assert_eq!(microvolts(&first), Some(3_300_000), "the supply of the converter: {first:?}");
    mock.with(|state| state.faults.vdda_mv = Some(3_100));
    let second = mock.next(&mut observed.updates);
    assert_eq!(microvolts(&second), Some(3_100_000), "read anew: {second:?}");
    mock.next(&mut observed.updates);
    let until = timer.until.lock().expect("no test panics here").clone();
    assert_eq!(until, [20_000_000, 40_000_000], "the first reading at once, then one every 20 ms");
}

#[test]
fn a_recording_that_names_no_rate_gets_the_usual_one() {
    let mock = MockPortwright::start();
    let converter = converter(&mock, Arc::default());
    let observed = observe(&converter, &VDDA, VOLTAGE, ObserveMode::OnChange { min: Micros::new(0) });
    assert_eq!(observed.granted.first().map(|granted| granted.mode), Some(ObserveMode::Periodic { every: PERIOD }));
}

#[test]
fn a_recording_that_names_no_rate_takes_the_one_the_host_set() {
    let mock = MockPortwright::start();
    let every = Micros::new(20_000);
    let converter = converter(&mock, Arc::default()).read_every(every);
    let granted = |mode| observe(&converter, &VDDA, VOLTAGE, mode).granted.first().map(|granted| granted.mode);
    assert_eq!(granted(ObserveMode::OnChange { min: Micros::new(0) }), Some(ObserveMode::Periodic { every }));
    let own = ObserveMode::Periodic { every: Micros::new(5_000) };
    assert_eq!(granted(own), Some(own), "an observer that names a rate gets that one");
}

#[test]
fn a_channel_without_power_leaves_a_gap_and_goes_on() {
    let mock = MockPortwright::start();
    let converter = converter(&mock, Arc::default());
    let mut observed = observe(&converter, &SBU1, VOLTAGE, ObserveMode::Periodic { every: PERIOD });
    let without = mock.next(&mut observed.updates);
    assert_eq!(without, Observed::Missed { updates: 1 }, "SBU has no supply after a start");
    let reading = Reading { value: NumericValue::I32(1_800), raw: 0, t: Second::milli(5_i32) };
    mock.answer("adc.read", &Ok::<Reading, AdcError>(reading));
    let with = mock.next(&mut observed.updates);
    assert_eq!(microvolts(&with), Some(1_800_000), "{with:?}");
    let Observed::Value { t: Some(at), .. } = with else {
        panic!("a value has the converter's time: {with:?}");
    };
    assert_eq!(at, Second::milli(5_i32));
}

#[test]
fn a_property_of_another_unit_is_refused() {
    let mock = MockPortwright::start();
    let converter = converter(&mock, Arc::default());
    let observed = observe(&converter, &VDDA, 2, ObserveMode::Periodic { every: PERIOD });
    assert!(observed.granted.is_empty(), "vdda is no temperature: {:?}", observed.granted);
    let refused: Vec<_> = observed.refused.iter().map(|refused| (refused.index, refused.reason)).collect();
    assert_eq!(refused, [(2, ObserveRefusal::NoSuchIndex)]);
}
