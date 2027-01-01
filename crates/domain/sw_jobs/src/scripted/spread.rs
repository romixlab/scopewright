//! The deviations of the means a script made (TL-387), on a series of their own in the run of the means.
//!
//! It has a value at the time of each value of the means, NaN where nobody knows how far off that one may be. So both lie
//! on the same grids of time. A relation ties it to them, and it is no track of the result.

use std::collections::BTreeMap;
use sw_api_types::{RunId, SessionTime};
use sw_capture::eventfull_store::describe::track_def_id;
use sw_reader::{SPREAD, spread_relation};
use sw_script::analysis::Spread;
use ww_tape::{TrackDefOwned, TrackKey, TrackNum};

use super::write::HOLDS;

/// The key of the identity of a series of deviations: its dimensions are those of the means, but for what it holds.
const SPREAD_KEY: u64 = 0x5c21_97a6;

/// The deviation of each of `points`, at its time; `None` where no point has one. A later value at the time of a mean is not
/// that mean.
pub(super) fn beside(points: &[(SessionTime, f64)], spread: &[Spread]) -> Option<Vec<(SessionTime, f64)>> {
    if spread.is_empty() {
        return None;
    }
    let known: BTreeMap<i64, &Spread> = spread.iter().map(|spread| (spread.at.raw(), spread)).collect();
    let of = |(at, value): &(SessionTime, f64)| {
        let known = known.get(&at.raw()).filter(|known| known.mean.to_bits() == value.to_bits());
        (*at, known.map_or(f64::NAN, |known| known.deviation))
    };
    Some(points.iter().map(of).collect())
}

/// The definition of the deviations of `means`, a track of `run`, as its track `number`.
pub(super) fn def(means: &TrackDefOwned, number: u32, run: RunId) -> TrackDefOwned {
    let mut def = means.clone();
    def.number = TrackNum::new(number);
    def.key = TrackKey(SPREAD_KEY);
    for dimension in def.dimensions.iter_mut().filter(|dimension| dimension.name == HOLDS) {
        SPREAD.clone_into(&mut dimension.value);
    }
    def.label = crate::work::bounded::<{ super::write::LABEL_MAX }>(&format!("± {}", means.label)).to_string();
    def.relations = vec![spread_relation(run, track_def_id(means))];
    def
}

#[cfg(test)]
mod tests {
    use super::*;
    use ww_si::Nanos;

    fn at(ns: i64) -> SessionTime {
        SessionTime::new(Nanos::new(ns))
    }

    #[test]
    fn each_mean_has_its_deviation_and_another_value_none() {
        let spread = [(1, 2.0, 0.5), (3, 4.0, 0.25)].map(|(ns, mean, deviation)| Spread { at: at(ns), mean, deviation });
        let points = [(at(1), 2.0), (at(2), 2.0), (at(3), 9.0)];
        let beside = beside(&points, &spread).expect("one is known");
        assert_eq!(beside[0], (at(1), 0.5));
        assert!(beside[1].1.is_nan(), "no mean: {beside:?}");
        assert!(beside[2].1.is_nan(), "a value put over the mean: {beside:?}");
        assert_eq!(super::beside(&points, &[]), None, "no series without a deviation");
    }
}
