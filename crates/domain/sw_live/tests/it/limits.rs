//! How much is kept, and of how many items.

use crate::bench::{EVERY, feeder, gaps, item, live, ms, value};
use sw_live::{Feeder, LIVE_TRACKS_MAX, Live, LiveError, OwnValue, SPAN_MAX};
use ww_si::prefix::Milli;
use ww_si::units::Ampere;
use ww_si::{Fixed, Watt};

fn name(rail: u32) -> String {
    format!("rail[{rail}].current")
}

fn give(feeder: &mut Feeder, rail: u32, at: i64) {
    let current = Fixed::<Ampere, Milli, i32>::new(i32::try_from(at % 1_000).expect("under 1 000"));
    feeder.take(&value(&name(rail), None, &current), ms(at));
}

#[test]
fn one_item_too_many_is_refused_until_another_is_free() {
    let live = live();
    let max = u32::from(LIVE_TRACKS_MAX.get());
    let (mut panel, mut other) = (feeder(&live, EVERY), feeder(&live, EVERY));
    give(&mut other, 0, 0);
    for rail in 1..max {
        give(&mut panel, rail, 0);
    }
    give(&mut panel, max, 0);
    assert_eq!(live.track(&item(&name(max))), None);
    let refused = live.refused(&item(&name(max)));
    assert!(
        matches!(refused.as_deref(), Some(LiveError::TooMany { max }) if *max == LIVE_TRACKS_MAX),
        "{refused:?}"
    );

    drop(other);
    give(&mut panel, max, 1_000);
    assert!(live.track(&item(&name(max))).is_some(), "the item nobody follows made room");
    assert!(live.refused(&item(&name(max))).is_none());
    assert_eq!(live.track(&item(&name(0))), None);
}

/// Gives 64 items a value each 50 ms until the store forgets the first ones; how long that took, in seconds.
fn seconds_until_full(live: &Live, mut give: impl FnMut(u32, i64)) -> i64 {
    let held = || live.captures().held().expect("a store in memory").expect("it tells what it holds");
    let mut values = 0_u64;
    for round in 0..40_000_i64 {
        for rail in 0..64 {
            give(rail, round * 50);
        }
        values += 64;
        let now = held();
        if now.dropped.get() > 0 {
            let bytes = (now.bytes.get() + now.dropped.get()) / values;
            println!("{} s of 64 items at 20 values a second in 8 MiB, {bytes} bytes a value", round / 20);
            // the piece being written is dropped once it is whole
            assert!(now.bytes.get() <= 10 << 20, "{} bytes are past the limit", now.bytes.get());
            return round / 20;
        }
    }
    panic!("the store forgot nothing in 2 000 s: {:?}", held());
}

#[test]
fn eight_mebibytes_hold_the_longest_span_and_what_goes_makes_no_gap() {
    let live = live();
    let mut feeder = feeder(&live, EVERY);
    let seconds = seconds_until_full(&live, |rail, at| give(&mut feeder, rail, at));
    assert!(seconds >= i64::from(SPAN_MAX.get() / 1_000), "only {seconds} s");
    assert!(gaps(&live, &name(0)).is_empty());
}

#[test]
fn eight_mebibytes_hold_the_longest_span_of_values_that_hold() {
    let live = live();
    let mut feeder = feeder(&live, EVERY);
    let names: Vec<String> = (0..64).map(|n| format!("power{n}")).collect();
    let seconds = seconds_until_full(&live, |n, at| {
        let watts = u32::try_from(at % 1_000).expect("under 1 000");
        let name = &names[usize::try_from(n).expect("under 64")];
        feeder.put(name, OwnValue::Power(Watt::milli(watts)), ms(at));
    });
    assert!(seconds >= i64::from(SPAN_MAX.get() / 1_000), "only {seconds} s");
}
