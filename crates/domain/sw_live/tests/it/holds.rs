//! How far a value is known that the device sends after a change alone.

use crate::bench::{
    CURRENT, EVERY, ROLE, SUPPLY, VOLTAGE, after, api, covered, current, currents, feeder, gaps, item, live, missed, ms, supply, ticks,
    unknown_from, voltage,
};
use sw_fake_device::Supply;
use sw_live::{Feeder, OwnValue};
use sw_tree::Change;
use ww_si::prefix::Milli;
use ww_si::units::Volt;
use ww_si::{Fixed, Millis, Watt};

/// Draws a frame each 16 ms from `from` to `to`, in which nothing comes.
fn frames(feeder: &mut Feeder, from: i64, to: i64) {
    for at in (from..to).step_by(16).chain([to]) {
        feeder.hold(ms(at));
    }
}

#[test]
fn every_value_that_comes_tells_how_far_its_track_is_written() {
    let live = live();
    let mut feeder = feeder(&live, EVERY);
    feeder.take(&supply(None, Supply::Host), ms(1_000));
    assert_eq!(covered(&live, SUPPLY), Some(ms(1_000)));
    feeder.take(&supply(None, Supply::Host), ms(2_000));
    assert_eq!(covered(&live, SUPPLY), Some(ms(2_000)), "the same value was measured again");

    let samples = crate::bench::live();
    let mut feeder = crate::bench::feeder(&samples, EVERY);
    feeder.take(&current(None, 1), ms(1_000));
    feeder.take(&current(None, 2), ms(1_010));
    assert_eq!(currents(&samples), [1_000], "the second comes too soon to be kept");
    assert_eq!(covered(&samples, CURRENT), Some(ms(1_010)));
}

#[test]
fn a_steady_value_holds_up_to_now_while_the_link_is_up() {
    for (name, change) in [
        (SUPPLY, supply(None, Supply::Host)),
        (VOLTAGE, voltage(None, 5_000)),
        (CURRENT, current(None, 1)),
    ] {
        let live = live();
        let mut feeder = feeder(&live, EVERY);
        assert_eq!(feeder.hold(ms(900)), None, "nothing came yet");
        feeder.take(&change, ms(1_000));
        assert_eq!(feeder.hold(ms(1_050)), Some(Millis::new(100)));
        assert_eq!(covered(&live, name), Some(ms(1_000)), "{name}: no step under 100 ms");
        frames(&mut feeder, 1_050, 21_000);
        assert!(covered(&live, name) > Some(ms(20_900)), "{name}: {:?}", covered(&live, name));
        feeder.hold(ms(21_100));
        assert_eq!(covered(&live, name), Some(ms(21_100)), "{name}");
        assert!(gaps(&live, name).is_empty(), "{name}");
    }
}

#[test]
fn a_lost_link_leaves_a_gap_from_where_the_value_was_known_last() {
    let live = live();
    let mut feeder = feeder(&live, EVERY);
    feeder.take(&supply(None, Supply::Host), ms(1_000));
    feeder.take(&voltage(None, 5_000), ms(1_000));
    feeder.hold(ms(21_000));
    feeder.take(&Change::Disconnected, ms(21_500));
    assert_eq!(feeder.hold(ms(23_000)), None, "nothing holds without a link");
    assert_eq!(covered(&live, SUPPLY), Some(ms(21_000)));
    assert_eq!(unknown_from(&live, SUPPLY), Some(after(ms(21_000))));

    feeder.take(&Change::Resumed, ms(25_000));
    assert_eq!(feeder.hold(ms(25_000)), None, "no value came since");
    feeder.take(&supply(None, Supply::Host), ms(25_100));
    feeder.take(&voltage(None, 5_000), ms(25_100));
    let gap = [(after(ms(21_000)), ms(25_100))];
    assert_eq!(gaps(&live, SUPPLY), gap, "the same value again ends it");
    assert_eq!(gaps(&live, VOLTAGE), gap);
    feeder.hold(ms(30_000));
    assert_eq!(covered(&live, SUPPLY), Some(ms(30_000)), "it holds again");
}

#[test]
fn lost_updates_end_the_hold_of_their_level_alone() {
    let live = live();
    let mut feeder = feeder(&live, EVERY);
    feeder.take(&voltage(None, 5_000), ms(1_000));
    feeder.take(&supply(None, Supply::Host), ms(1_000));
    feeder.hold(ms(5_000));
    feeder.take(&missed("rail[0]"), ms(5_010));
    feeder.hold(ms(9_000));
    assert_eq!(covered(&live, VOLTAGE), Some(ms(5_000)), "the least of the two");
    assert_eq!(unknown_from(&live, SUPPLY), None);
    feeder.take(&Change::Disconnected, ms(9_010));
    assert_eq!(unknown_from(&live, SUPPLY), Some(after(ms(9_000))), "it held on");
}

#[test]
fn a_value_on_its_way_when_the_gap_began_ends_it() {
    let live = live();
    let mut feeder = feeder(&live, EVERY);
    feeder.take(&supply(Some(1_000), Supply::Host), ms(1_000));
    feeder.hold(ms(5_000));
    feeder.take(&missed(""), ms(5_010));
    feeder.take(&supply(Some(4_990), Supply::Jack), ms(5_020));
    assert_eq!(unknown_from(&live, SUPPLY), None);
    feeder.hold(ms(6_000));
    assert_eq!(covered(&live, SUPPLY), Some(ms(6_000)));
}

#[test]
fn the_last_of_many_changes_is_the_one_that_holds() {
    let live = live();
    let mut feeder = feeder(&live, EVERY);
    for n in 0..40_u32 {
        feeder.take(&voltage(None, n), ms(i64::from(n)));
    }
    let kept = ticks::<Fixed<Volt, Milli, u32>>(&live, VOLTAGE);
    assert!(kept.last() < Some(&39), "too many at once: {kept:?}");
    feeder.hold(ms(60));
    assert_eq!(ticks::<Fixed<Volt, Milli, u32>>(&live, VOLTAGE), kept, "more may come");
    feeder.hold(ms(200));
    assert_eq!(ticks::<Fixed<Volt, Milli, u32>>(&live, VOLTAGE).last(), Some(&39));
    assert_eq!(covered(&live, VOLTAGE), Some(ms(200)));
}

#[test]
fn a_dropped_feeder_holds_nothing_and_the_next_goes_on() {
    let live = live();
    let (mut first, mut second) = (feeder(&live, EVERY), feeder(&live, EVERY));
    first.take(&supply(None, Supply::Host), ms(0));
    second.take(&supply(None, Supply::Host), ms(0));
    second.hold(ms(500));
    assert_eq!(covered(&live, SUPPLY), Some(ms(0)), "only the one that writes");
    first.hold(ms(10_000));
    drop(first);
    assert_eq!(covered(&live, SUPPLY), Some(ms(10_000)));
    second.hold(ms(10_100));
    second.take(&supply(None, Supply::Jack), ms(30_000));
    assert_eq!(gaps(&live, SUPPLY).len(), 1, "nobody said for 20 s that it holds");
    drop(second);
    assert_eq!(live.track(&item(SUPPLY)), None);
}

#[test]
fn a_device_holds_none_of_the_values_of_another() {
    let live = live();
    let mut meter = feeder(&live, EVERY);
    let mut other = live.follow("meter1", EVERY);
    other.reached(&api());
    meter.take(&supply(None, Supply::Host), ms(1_000));
    other.take(&supply(None, Supply::Host), ms(1_000));
    meter.hold(ms(9_000));
    assert_eq!(covered(&live, SUPPLY), Some(ms(1_000)), "the track of the other holds the run back");
    other.take(&Change::Disconnected, ms(9_000));
    let own = live.track(&item(SUPPLY)).expect("a track");
    let theirs = live
        .track(&sw_live::LiveItem { role: "meter1".to_owned(), name: SUPPLY.to_owned() })
        .expect("a track");
    assert_eq!(own.run, theirs.run, "{ROLE} and the other share a run");
    let open = live.captures().store().open_gap(theirs.run.expect("its run"), theirs.track);
    assert_eq!(open, Some(after(ms(1_000))));
}

#[test]
fn a_power_holds_as_the_values_it_is_computed_from_and_a_level_does_not() {
    for (value, held) in [(OwnValue::Power(Watt::milli(5_u32)), 9_000), (OwnValue::Level(true), 1_000)] {
        let live = live();
        let mut feeder = feeder(&live, EVERY);
        feeder.put("own", value, ms(1_000));
        feeder.hold(ms(9_000));
        assert_eq!(covered(&live, "own"), Some(ms(held)));
    }
}
