//! How much is kept, and of how many items.

use crate::bench::{self, EVERY, ROLE, feeder, gaps, item, live, ms, value};
use sw_capture::Tick;
use sw_live::{Feeder, LIVE_TRACKS_MAX, Live, LiveError, LiveItem, OwnValue, SPAN_MAX};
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

/// What the live values of a project may take by default.
const MEMORY: u64 = 32 << 20;
/// How long the values go on, in seconds: the store fills after about 150 s of 64 values and forgets several times more.
const LONG: i64 = 500;
/// How often the span is looked at, in seconds.
const LOOK: i64 = 5;

/// What a store of [MEMORY] did over [LONG].
struct Filled {
    live: Live,
    /// The shortest span it held of the value looked at, once it had forgotten something, in seconds.
    shortest: Option<i64>,
    /// The most bytes it held.
    most: u64,
}

/// Lets `give` give its values each 50 ms for [LONG], and looks at the power `name` of the device `role`.
fn fill(live: Live, (role, name): (&str, &str), mut give: impl FnMut(i64)) -> Filled {
    let item = LiveItem { role: role.to_owned(), name: name.to_owned() };
    let mut filled = Filled { live, shortest: None, most: 0 };
    for second in 0..LONG {
        for round in 0..20 {
            give(second * 1_000 + round * 50);
        }
        let held = filled.live.captures().held().expect("a store in memory").expect("it tells what it holds");
        filled.most = filled.most.max(held.bytes.get());
        if held.dropped.get() > 0 && second % LOOK == 0 {
            let first = first(&filled.live, &item).expect("the newest values stay");
            let span = second - first.0 / 1_000_000_000;
            filled.shortest = Some(filled.shortest.map_or(span, |shortest| shortest.min(span)));
        }
    }
    println!("at least {:?} s, at most {} bytes", filled.shortest, filled.most);
    filled
}

/// The time of the oldest value the store has of `item`.
fn first(live: &Live, item: &LiveItem) -> Option<Tick> {
    let lane = live.track(item)?;
    let store = live.captures().store();
    let snapshot = store.snapshot().expect("the store reads");
    let track = snapshot.runs.get(&lane.run?)?.tracks.get(&lane.track)?;
    let read = track.items(None, store.cache()).expect("the track reads");
    read.items.first().map(|item| Tick(item.start))
}

/// A noisy value: no two in a row are equal, and none is told by those before.
fn noise(seed: i64) -> u32 {
    let mixed = seed.unsigned_abs().wrapping_add(1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    u32::try_from((mixed ^ (mixed >> 29)).wrapping_mul(0xBF58_476D_1CE4_E5B9) >> 54).expect("10 bits")
}

fn power(seed: i64) -> OwnValue {
    OwnValue::Power(Watt::milli(noise(seed)))
}

/// The span [SPAN_MAX] promises, in seconds.
fn promised() -> Option<i64> {
    Some(i64::from(SPAN_MAX.get() / 1_000))
}

#[test]
fn the_default_memory_holds_the_longest_span_of_64_values() {
    let live = bench::live_within(MEMORY);
    let mut feeder = feeder(&live, EVERY);
    let names: Vec<String> = (0..64).map(|n| format!("power{n}")).collect();
    let filled = fill(live.clone(), (ROLE, "power0"), |at| {
        for (n, name) in (0..).zip(&names) {
            feeder.put(name, power(at * 64 + n), ms(at));
        }
    });
    assert!(filled.shortest.is_some(), "the store forgot nothing");
    assert!(filled.shortest >= promised(), "only {:?} s", filled.shortest);
    // the pieces being written go once they are whole
    assert!(filled.most <= MEMORY + (4 << 20), "{} bytes are past the limit", filled.most);
    assert!(gaps(&filled.live, "power0").is_empty(), "what went leaves no gap");
}

/// Each dongle of a farm gives the reading of its meter and the power of it, both values that hold until the next.
#[test]
fn the_default_memory_holds_the_longest_span_of_20_dongles() {
    let live = bench::live_within(MEMORY);
    let roles: Vec<String> = (0..20).map(|n| format!("pw{n}")).collect();
    let mut feeders: Vec<Feeder> = roles.iter().map(|role| live.follow(role, EVERY)).collect();
    let filled = fill(live.clone(), ("pw0", "meter.power"), |at| {
        for (n, feeder) in (0..).zip(&mut feeders) {
            feeder.put("meter.reading", power(at * 64 + 2 * n), ms(at));
            feeder.put("meter.power", power(at * 64 + 2 * n + 1), ms(at));
        }
    });
    assert!(filled.shortest.is_none_or(|span| Some(span) >= promised()), "only {:?} s", filled.shortest);
    assert!(filled.most <= MEMORY + (4 << 20), "{} bytes are past the limit", filled.most);
}

#[test]
fn an_hour_of_steady_values_takes_no_more_memory_than_a_minute() {
    let live = bench::live_within(MEMORY);
    let mut feeder = feeder(&live, EVERY);
    let mut steady = |from: i64, to: i64| {
        for at in (from * 1_000..to * 1_000).step_by(100) {
            // half of them told again and again, half once and then held
            for rail in 0..8 {
                feeder.take(&value(&name(rail), None, &Fixed::<Ampere, Milli, i32>::new(69)), ms(at));
                if at == 0 {
                    feeder.put(&format!("power{rail}"), power(0), ms(at));
                }
            }
            feeder.hold(ms(at));
        }
        live.captures().held().expect("a store in memory").expect("it tells what it holds").bytes.get()
    };
    let (minute, hour) = (steady(0, 60), steady(60, 3_600));
    println!("{minute} bytes after a minute, {hour} after an hour");
    assert!(minute < 1 << 20, "memory is taken only as values come: {minute} bytes");
    assert!(hour < minute + (256 << 10), "{minute} bytes after a minute, {hour} after an hour");
}
