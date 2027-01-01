//! How much a script's result takes in a store, told before any of it is written.

use super::write::Unwritten;
use crate::analysis::added::RUN_BYTES;
use sw_api_types::SessionTime;
use sw_items::script::ScriptItemOwned;
use sw_script::{MadeData, MadeTrack};
use wire_weaver::shrink_wrap::SerializeShrinkWrapOwned as _;
use ww_si::Count;
use ww_si::units::Byte;

/// A track's definition, its index and what is left of its last chunk.
const TRACK_BYTES: u64 = 1 << 10;
/// An item beside its payload: its start, its end and its length.
const ITEM_HEAD_BYTES: u64 = 24;
/// A value, with its part of the summaries.
const VALUE_BYTES: u64 = 10;
/// What each change of the pace adds: the values after it begin a grid of their own.
const PACE_BYTES: u64 = 256;
/// Most a distance of two values differs from the one before at an even pace: the rounding of a time.
const ROUNDING_MAX: u64 = 1;

/// The most bytes `made` takes, its run written with `settings`.
///
/// # Errors
///
/// [Unwritten::Encode] for an item that does not fit its bytes.
pub(super) fn of(made: &[MadeTrack], settings: &str) -> Result<Count<Byte, u64>, Unwritten> {
    let run = RUN_BYTES.get().saturating_add(settings.len() as u64);
    made.iter().try_fold(Count::new(run), |sum: Count<Byte, u64>, track| {
        let data = match &track.data {
            MadeData::Series { points, spread, .. } if spread.is_empty() => series(points),
            // the deviations are a track of their own, as long as the means
            MadeData::Series { points, .. } => series(points).saturating_mul(2).saturating_add(TRACK_BYTES),
            MadeData::Items(made) => items(made)?,
        };
        Ok(Count::new(sum.get().saturating_add(TRACK_BYTES).saturating_add(data)))
    })
}

/// The most bytes `made` take.
fn items(made: &[((SessionTime, SessionTime), ScriptItemOwned)]) -> Result<u64, Unwritten> {
    made.iter().try_fold(0_u64, |sum, (_, item)| {
        let payload = item.to_ww_bytes_owned()?.len() as u64;
        Ok(sum.saturating_add(payload).saturating_add(ITEM_HEAD_BYTES))
    })
}

/// The most bytes the values `points` take.
fn series(points: &[(SessionTime, f64)]) -> u64 {
    let apart = |two: &[(SessionTime, f64)]| match two {
        [(one, _), (next, _)] => next.raw().abs_diff(one.raw()),
        _ => 0,
    };
    let distances: Vec<u64> = points.windows(2).map(apart).collect();
    let is_change = |two: &&[u64]| matches!(two, [one, next] if one.abs_diff(*next) > ROUNDING_MAX);
    let changes = distances.windows(2).filter(is_change).count() as u64;
    let values = (points.len() as u64).saturating_mul(VALUE_BYTES);
    values.saturating_add(changes.saturating_mul(PACE_BYTES))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::added::held;
    use crate::scripted::write::{SettingsOwned, Target, write};
    use sw_analyses_api::ResultLane;
    use sw_items::script::Verdict;
    use sw_script::analysis::Spread;
    use sw_script_api::{ScriptId, ScriptRevision};
    use ww_api::prelude::MaxLen;
    use ww_si::Nanos;

    fn at(ns: i64) -> SessionTime {
        SessionTime::new(Nanos::new(ns))
    }

    fn values(times: impl Iterator<Item = i64>) -> MadeData {
        // a value of no pattern: a store may pack others
        let value = |ns: i64| f64::from_bits(0x3ff0_0000_0000_0000 | (ns.wrapping_mul(6_364_136_223_846_793_005) >> 12).unsigned_abs());
        MadeData::Series {
            unit: "V".to_owned(),
            points: times.map(|ns| (at(ns), value(ns))).collect(),
            spread: Vec::new(),
        }
    }

    /// `data` with a deviation for each value.
    fn averaged(data: MadeData) -> MadeData {
        let MadeData::Series { unit, points, .. } = data else {
            panic!("a series")
        };
        let spread = |(at, mean): &(SessionTime, f64)| Spread { at: *at, mean: *mean, deviation: mean.sqrt() };
        MadeData::Series { spread: points.iter().map(spread).collect(), unit, points }
    }

    fn items(count: i64) -> MadeData {
        let item = |ns: i64| ScriptItemOwned {
            title: MaxLen::new(format!("item {ns}")).expect("short"),
            verdict: Verdict::Unchecked,
            values: MaxLen::new(Vec::new()).expect("none"),
            bytes: MaxLen::new(vec![7; 40]).expect("short"),
        };
        MadeData::Items((0..count).map(|ns| ((at(ns), at(ns + 1)), item(ns))).collect())
    }

    #[test]
    fn no_result_takes_more_than_its_size() {
        let late = |n: i64| (n.wrapping_mul(6_364_136_223_846_793_005) >> 33).rem_euclid(2_000);
        let cases = [
            ("none", items(0)),
            ("one value", values(0..1)),
            ("an even pace", values((0..100_000).map(|n| n * 1_000))),
            ("an even pace of rounded times", values((0..100_000).map(|n| n * 1_000 / 3))),
            ("no pace", values((0..100_000).map(|n| n * 50_000 + late(n)))),
            ("means", averaged(values((0..100_000).map(|n| n * 1_000)))),
            ("means at no pace", averaged(values((0..100_000).map(|n| n * 50_000 + late(n))))),
            ("one item", items(1)),
            ("many items", items(20_000)),
        ];
        let (captures, input) = crate::scripted::samples::tests::recorded(&[1, 2, 3]);
        let settings = SettingsOwned {
            script: ScriptId(1),
            revision: ScriptRevision(1),
            settings: String::new(),
            lane: ResultLane(0),
            span: None,
        };
        let target = Target { captures: &captures, input, range: None, settings: &settings };
        for (nonce, (name, data)) in (100..).zip(cases) {
            let made = vec![MadeTrack { name: name.to_owned(), data }];
            let size = of(&made, "").expect("it encodes");
            let written = write(&target, captures.run_options(nonce), made, &|| false).expect("written");
            let held = held(&captures, written.output().run).expect("it reads");
            assert!(held <= size, "{name}: {held:?} of at most {size:?}");
        }
    }
}
