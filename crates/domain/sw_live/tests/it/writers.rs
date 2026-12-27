//! Which of several feeders writes an item.

use crate::bench::{CURRENT, EVERY, SUPPLY, current, currents, feeder, gaps, item, live, ms, supply, unknown_from};
use sw_fake_device::Supply;
use sw_tree::Change;
use ww_si::Millis;

const SLOW: Millis<u32> = Millis::new(200);

#[test]
fn the_feeder_with_the_shortest_time_writes() {
    let live = live();
    let (mut slow, mut fast) = (feeder(&live, SLOW), feeder(&live, EVERY));
    for n in 0..20_i64 {
        let at = ms(n * 50);
        fast.take(&current(None, 1), at);
        slow.take(&current(None, 1), at);
    }
    let expected: Vec<i64> = (0..20).map(|n| n * 50).collect();
    assert_eq!(currents(&live), expected, "each value once");
}

#[test]
fn of_equals_the_first_writes_and_the_next_goes_on_without_a_gap() {
    let live = live();
    let (mut first, mut second) = (feeder(&live, EVERY), feeder(&live, EVERY));
    second.take(&current(None, 1), ms(0));
    first.take(&current(None, 1), ms(100));
    second.take(&current(None, 1), ms(200));
    assert_eq!(currents(&live), [0, 100], "the second gives way once the first follows it");
    drop(first);
    second.take(&current(None, 1), ms(300));
    assert_eq!(currents(&live), [0, 100, 300]);
    assert!(gaps(&live, CURRENT).is_empty());
}

#[test]
fn the_next_writer_does_not_write_the_same_value_again() {
    let live = live();
    let (mut first, mut second) = (feeder(&live, EVERY), feeder(&live, EVERY));
    first.take(&current(Some(7_000), 1), ms(1_000));
    drop(first);
    second.take(&current(Some(7_000), 1), ms(1_000));
    second.take(&current(Some(7_050), 1), ms(1_050));
    assert_eq!(currents(&live), [1_000, 1_050]);
}

#[test]
fn a_feeder_whose_link_broke_leaves_the_item_to_the_next() {
    let live = live();
    let (mut first, mut second) = (feeder(&live, EVERY), feeder(&live, SLOW));
    first.take(&current(None, 1), ms(0));
    second.take(&current(None, 1), ms(0));
    first.take(&Change::Disconnected, ms(10));
    second.take(&current(None, 1), ms(200));
    assert_eq!(currents(&live), [0, 200]);
    first.take(&current(None, 1), ms(400));
    second.take(&current(None, 1), ms(410));
    assert_eq!(currents(&live), [0, 200, 400], "back, it writes again");
}

#[test]
fn a_new_feeder_of_the_device_takes_the_track_of_the_old_one_over() {
    let live = live();
    let mut old = feeder(&live, EVERY);
    old.take(&current(None, 1), ms(0));
    old.take(&supply(None, Supply::Host), ms(0));
    let lane = live.track(&item(CURRENT));
    let mut new = feeder(&live, SLOW);
    drop(old);
    assert_eq!(live.track(&item(CURRENT)), lane, "it stays while the device has a feeder");
    new.take(&current(None, 1), ms(200));
    new.take(&supply(None, Supply::Host), ms(200));
    assert_eq!(live.track(&item(CURRENT)), lane);
    assert_eq!(currents(&live), [0, 200]);
    assert!(gaps(&live, CURRENT).is_empty(), "it goes on");
    assert_eq!(unknown_from(&live, SUPPLY), None);
}

#[test]
fn a_new_feeder_that_comes_late_leaves_a_gap() {
    let live = live();
    let mut old = feeder(&live, EVERY);
    old.take(&current(None, 1), ms(0));
    let mut new = feeder(&live, EVERY);
    drop(old);
    new.take(&current(None, 1), ms(5_000));
    assert_eq!(gaps(&live, CURRENT).len(), 1, "nobody measured for 5 s");
}

#[test]
fn an_item_nobody_follows_ends_its_track_and_takes_it_up_again_after_a_gap() {
    let live = live();
    let mut first = feeder(&live, EVERY);
    first.take(&current(None, 1), ms(0));
    let lane = live.track(&item(CURRENT));
    drop(first);
    assert_eq!(live.track(&item(CURRENT)), None);

    let mut second = feeder(&live, EVERY);
    second.take(&current(None, 1), ms(1_000));
    assert_eq!(live.track(&item(CURRENT)), lane);
    assert_eq!(currents(&live), [0, 1_000]);
    assert_eq!(gaps(&live, CURRENT).len(), 1);
}
