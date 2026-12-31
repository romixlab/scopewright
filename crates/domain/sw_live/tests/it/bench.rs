//! A live store, the changes of a fake meter, and the tracks read back.

use std::sync::Arc;
use sw_capture::eventfull_store::describe::track_def_id;
use sw_capture::{RunId, Tick, TrackId};
use sw_fake_device::{FakeMeter, FakeNumbers, Supply};
use sw_live::{Feeder, Live, LiveItem};
use sw_session_clock::SessionClock;
use sw_tree::{Change, Value};
use wire_weaver::by_path::{ByPath as _, decode};
use wire_weaver::shrink_wrap::{DeserializeShrinkWrapOwned, SerializeShrinkWrapOwned};
use ww_self::ApiBundleOwned;
use ww_si::prefix::Milli;
use ww_si::units::{Ampere, Item, Volt};
use ww_si::{Count, Fixed, Millis, Second};
use ww_tape::TrackDefOwned;

/// The role of the meter.
pub const ROLE: &str = "meter0";
/// A number the device takes in samples.
pub const CURRENT: &str = "rail[0].current";
/// A number the device sends after a change.
pub const VOLTAGE: &str = "rail[0].voltage";
/// A value that holds until the next.
pub const SUPPLY: &str = "supply";
/// The time between two values of a panel.
pub const EVERY: Millis<u32> = Millis::new(50);

/// A store of 8 MiB.
pub fn live() -> Live {
    live_within(8 << 20)
}

/// A store of `memory` bytes.
pub fn live_within(memory: u64) -> Live {
    Live::new(Count::new(memory), SessionClock::new([1; 16], Tick(0))).expect("a store in memory")
}

/// The API of the meter.
pub fn api() -> Arc<ApiBundleOwned> {
    FakeMeter::new().api().expect("the fake describes itself")
}

/// The API of another device.
pub fn other_api() -> Arc<ApiBundleOwned> {
    FakeNumbers::new().api().expect("the fake describes itself")
}

/// A feeder of the meter that reached it.
pub fn feeder(live: &Live, every: Millis<u32>) -> Feeder {
    let mut feeder = live.follow(ROLE, every);
    feeder.reached(&api());
    feeder
}

/// The tick `ms` after the session began.
pub fn ms(ms: i64) -> Tick {
    Tick(ms * 1_000_000)
}

/// The item `name` of the meter.
pub fn item(name: &str) -> LiveItem {
    LiveItem { role: ROLE.to_owned(), name: name.to_owned() }
}

/// The value `value` of `name`, which the device took at `at` of its own clock, in milliseconds.
pub fn value<T: SerializeShrinkWrapOwned>(name: &str, at: Option<u32>, value: &T) -> Change {
    Change::Value(Value::of(name, at.map(Second::milli), value).expect("a small value"))
}

/// A current of the first rail.
pub fn current(at: Option<u32>, milli: i32) -> Change {
    value(CURRENT, at, &Fixed::<Ampere, Milli, i32>::new(milli))
}

/// A voltage of the first rail.
pub fn voltage(at: Option<u32>, milli: u32) -> Change {
    value(VOLTAGE, at, &Fixed::<Volt, Milli, u32>::new(milli))
}

/// Where the meter takes its power from.
pub fn supply(at: Option<u32>, from: Supply) -> Change {
    value(SUPPLY, at, &from)
}

/// Updates of `level` that were lost.
pub fn missed(level: &str) -> Change {
    Change::Missed(level.to_owned(), Count::<Item, u64>::new(3))
}

/// The values on the track of `name`, in order, each with its tick.
pub fn read<T: DeserializeShrinkWrapOwned>(live: &Live, name: &str) -> Vec<(Tick, T)> {
    let lane = live.track(&item(name)).expect("the item has a track");
    let store = live.captures().store();
    let snapshot = store.snapshot().expect("the store reads");
    let run = snapshot.runs.get(&lane.run.expect("a live track is read in its run")).expect("the run is there");
    let items = run
        .tracks
        .get(&lane.track)
        .expect("the track is there")
        .items(None, store.cache())
        .expect("the track reads");
    items
        .items
        .iter()
        .map(|item| (Tick(item.start), decode(&item.payload).expect("its type")))
        .collect()
}

/// How `run` defines `track`.
pub fn definition(live: &Live, run: Option<RunId>, track: TrackId) -> TrackDefOwned {
    let run = run.expect("a live track is read in its run");
    let described = live.captures().store().described(run).expect("the run is described");
    described
        .tracks
        .values()
        .find(|def| track_def_id(def) == track)
        .expect("the run defines it")
        .clone()
}

/// The ticks of the values on the track of `name`, in milliseconds.
pub fn ticks<T: DeserializeShrinkWrapOwned>(live: &Live, name: &str) -> Vec<i64> {
    read::<T>(live, name).iter().map(|(at, _)| at.0 / 1_000_000).collect()
}

/// The ticks of the currents.
pub fn currents(live: &Live) -> Vec<i64> {
    ticks::<Fixed<Ampere, Milli, i32>>(live, CURRENT)
}

/// The gaps on the track of `name`, each from its first tick to the one it ends at.
pub fn gaps(live: &Live, name: &str) -> Vec<(Tick, Tick)> {
    let lane = live.track(&item(name)).expect("the item has a track");
    let run = lane.run.expect("a live track is read in its run");
    let gaps = live.captures().store().gaps(run, lane.track);
    gaps.into_iter().map(|gap| (gap.start(), gap.end())).collect()
}

/// Where the value of `name` is unknown from, until its next one.
pub fn unknown_from(live: &Live, name: &str) -> Option<Tick> {
    let lane = live.track(&item(name)).expect("the item has a track");
    live.captures().store().open_gap(lane.run.expect("a live track is read in its run"), lane.track)
}

/// Up to where the readers of the run of `name` are told that all its tracks are written: with one track, that one.
pub fn covered(live: &Live, name: &str) -> Option<Tick> {
    let lane = live.track(&item(name)).expect("the item has a track");
    let captures = live.captures();
    captures.store().covered(lane.run.expect("a live track is read in its run"), captures.clock().key())
}

/// The tick after `at`.
pub fn after(at: Tick) -> Tick {
    Tick(at.0 + 1)
}
