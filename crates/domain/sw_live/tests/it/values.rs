//! Where the values stand, and which of them are kept.

use crate::bench::{CURRENT, EVERY, ROLE, VOLTAGE, current, currents, definition, feeder, item, live, ms, read, ticks, value, voltage};
use sw_capture::{DEVICE_DIMENSION, Tick};
use sw_live::LiveError;
use sw_tree::Change;
use wire_weaver::CallContext;
use wire_weaver::by_path::ByPath as _;
use wire_weaver::shrink_wrap::SerializeShrinkWrapOwned as _;
use ww_si::prefix::Milli;
use ww_si::units::{Ampere, Volt};
use ww_si::{Fixed, Second};

#[test]
fn a_reading_is_there_at_its_time() {
    let live = live();
    let mut feeder = feeder(&live, EVERY);
    assert_eq!(live.track(&item(CURRENT)), None, "nothing came yet");
    feeder.take(&Change::Up, ms(900));
    feeder.take(&current(Some(5_000), 480), ms(1_000));
    feeder.take(&current(Some(5_100), -120), ms(1_130));
    let expected = [(ms(1_000), Fixed::<Ampere, Milli, i32>::new(480)), (ms(1_100), Fixed::new(-120))];
    assert_eq!(read(&live, CURRENT), expected, "the first arrived at once, the second 30 ms late");
    assert!(live.refused(&item(CURRENT)).is_none());
}

#[test]
fn a_reading_without_a_time_stands_at_its_arrival() {
    let live = live();
    let mut feeder = feeder(&live, EVERY);
    feeder.take(&voltage(None, 5_000), ms(1_000));
    feeder.take(&voltage(None, 5_010), ms(1_730));
    assert_eq!(ticks::<Fixed<Volt, Milli, u32>>(&live, VOLTAGE), [1_000, 1_730]);
    assert_eq!(feeder.at(Second::milli(1_u32)), None, "the device told no time");
}

#[test]
fn the_time_of_a_value_is_told_as_the_value_is_placed() {
    let live = live();
    let mut feeder = feeder(&live, EVERY);
    feeder.take(&current(Some(5_000), 1), ms(1_000));
    feeder.take(&current(Some(5_100), 2), ms(1_130));
    assert_eq!(feeder.at(Second::milli(5_100_u32)), Some(ms(1_100)));
}

#[test]
fn the_last_seconds_stay_also_after_the_device_starts_again() {
    let live = live();
    let mut feeder = feeder(&live, EVERY);
    for second in 0..100_u32 {
        feeder.take(&current(Some(second * 1_000), 1), ms(i64::from(second) * 1_000));
    }
    feeder.take(&current(Some(10), 2), ms(100_000));
    let expected: Vec<i64> = (0..=100).map(|second| second * 1_000).collect();
    assert_eq!(currents(&live), expected);
}

#[test]
fn a_late_reading_goes_to_its_place() {
    let live = live();
    let mut feeder = feeder(&live, EVERY);
    for (at, arrived) in [(20_000, 20_000), (21_000, 21_000), (20_500, 21_010), (22_000, 22_000)] {
        feeder.take(&current(Some(at), 1), ms(arrived));
    }
    assert_eq!(currents(&live), [20_000, 20_500, 21_000, 22_000]);
}

#[test]
fn every_sample_of_the_meter_leaves_the_whole_span() {
    let live = live();
    let mut feeder = feeder(&live, EVERY);
    let step = 625_000_i64;
    for n in 0..16_000_i64 {
        let at = Tick(n * step);
        let time = u64::try_from(at.0).expect("after the start");
        let sample = Fixed::<Ampere, Milli, i32>::new(i32::try_from(n).expect("a small number"));
        let sample = sw_tree::Value::of(CURRENT, Some(Second::nano(time)), &sample).expect("a small value");
        feeder.take(&Change::Value(sample), at);
    }
    let read = currents(&live);
    assert!((199..=201).contains(&read.len()), "{} values of 10 s", read.len());
    assert_eq!(read.first(), Some(&0));
    assert!(read.last().is_some_and(|last| *last >= 9_900), "up to the end: {:?}", read.last());
    let apart = read.windows(2).map(|pair| pair[1] - pair[0]).max();
    assert!(apart.is_some_and(|apart| apart <= 51), "no hole: {apart:?} ms");
}

#[test]
fn an_item_that_is_no_property_has_no_track() {
    let live = live();
    let mut feeder = feeder(&live, EVERY);
    for name in ["nothing[3].here", "rail"] {
        feeder.take(&value(name, None, &7_u32), ms(20));
        assert_eq!(live.track(&item(name)), None);
        assert!(matches!(live.refused(&item(name)).as_deref(), Some(LiveError::NoTrack(refused)) if *refused == item(name)));
    }
}

/// A panel reads such a property each second. Its chart said that there is no value to draw over time.
#[test]
fn a_property_that_cannot_be_observed_has_a_track_of_what_was_read() {
    let live = live();
    let mut feeder = feeder(&live, EVERY);
    for (at, number) in [(1_000, 7_u32), (2_000, 9)] {
        feeder.take(&value("number", None, &number), ms(at));
    }
    assert_eq!(read::<u32>(&live, "number"), [(ms(1_000), 7), (ms(2_000), 9)]);
    assert!(live.refused(&item("number")).is_none());
}

#[test]
fn the_track_is_defined_as_a_recording_defines_it() {
    let live = live();
    let mut feeder = feeder(&live, EVERY);
    feeder.take(&current(None, 1), ms(10));
    let lane = live.track(&item(CURRENT)).expect("a track");

    let meter = sw_fake_device::FakeMeter::new();
    let found = futures_lite::future::block_on(sw_devices::device_streams(&meter, &CallContext::local())).expect("its streams");
    let stream = found.streams.into_iter().find(|stream| stream.name == CURRENT).expect("the current");
    let api = meter.api().expect("the fake describes itself");
    let hash = sw_device_capture::bundle_hash(&api.to_ww_bytes_owned().expect("the API encodes"));
    let source = sw_device_capture::DeviceSource {
        role: ROLE.to_owned(),
        api,
        hash,
        stream,
        extent: None,
        module: None,
        origin: None,
    };
    let mut recording = live.captures().begin(1).expect("a run");
    let (track, _writer) = recording.add_device(&source).expect("a track");
    assert_eq!(lane.track, track, "one identity");

    let def = definition(&live, lane.run, track);
    let recorded = definition(&live, Some(recording.id()), track);
    assert_eq!(
        (&def.label, &def.items, &def.repeat, &def.kind),
        (&recorded.label, &recorded.items, &recorded.repeat, &recorded.kind)
    );
    assert!(def.dimensions.iter().any(|dimension| dimension.name == DEVICE_DIMENSION && dimension.value == ROLE));
}
