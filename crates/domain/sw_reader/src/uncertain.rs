//! How far off a value may be, and who says so (TL-387).
//!
//! Two sources are known: the accuracy that a device declares for an item in its API, and the spread of the samples that
//! the app averaged. A track without one of them has no uncertainty: none is ever assumed.
//!
//! The spread of a series of means is a series of its own in the same run, with a deviation at the time of each mean. A
//! relation of the tape without values, [SPREAD], ties it to the means, so a project opened again finds it. It is no
//! track a person sees: [spreads] says which tracks to leave out of a list.

use eventfull_store::describe::{Described, track_def_id};
use eventfull_view::series::LaneDigits;
use std::collections::BTreeMap;
use sw_capture::{RunId, TrackId};
use sw_device_capture::DeviceSource;
use ww_tape::{RelationDefOwned, RelationIndex, RelationTarget, RelationValues, TrackDefOwned};

/// The name of the relation from a series of deviations to the means they belong to.
pub const SPREAD: &str = "spread";
/// What the uncertainty of a mean is, in words.
const AVERAGED: &str = "One standard deviation of the samples the app averaged";
/// Most significant digits of a value with an uncertainty; the uncertainty decides how many of them are written.
const DIGITS_MAX: u8 = 12;

/// How accurate a device says a value is: a part of the reading and a fixed part, added.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Accuracy {
    /// The part that grows with the reading: 0.001 for 0.1 %.
    pub of_reading: f64,
    /// The part every reading has, in the unit of the value.
    pub fixed: f64,
}

impl Accuracy {
    /// How far off `reading` may be; `None` where one of the parts is no size.
    #[must_use]
    pub fn of(self, reading: f64) -> Option<f64> {
        let is_size = |part: f64| part.is_finite() && part >= 0.0;
        let parts = is_size(self.of_reading) && is_size(self.fixed);
        let off = reading.abs() * self.of_reading + self.fixed;
        (parts && off.is_finite()).then_some(off)
    }
}

/// Where a track has the uncertainty of its values from. A band on its lane is drawn from the same.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UncertaintyFrom {
    /// The API of its device declares an accuracy.
    Declared(Accuracy),
    /// Its values are means that the app computed; this track of the same run holds their deviations.
    Spread(TrackId),
}

impl UncertaintyFrom {
    /// The source of the uncertainty of the track `def`, whose device declares the accuracy `declared`; `spreads` are those of
    /// its run. `None` for a track nothing is known of.
    #[must_use]
    pub fn of(def: &TrackDefOwned, declared: Option<Accuracy>, spreads: &BTreeMap<TrackId, TrackId>) -> Option<Self> {
        let spread = spreads.get(&track_def_id(def)).copied().map(Self::Spread);
        spread.or(declared.map(Self::Declared))
    }

    /// What it is, in words: the source and its numbers, `unit` after those that have it.
    #[must_use]
    pub fn words(self, unit: &str) -> String {
        match self {
            Self::Declared(Accuracy { of_reading, fixed }) => {
                let part = shortest(of_reading * 100.0);
                format!("The accuracy the device declares: {part} % of the reading + {}", size_text(fixed, unit))
            }
            Self::Spread(_) => AVERAGED.to_owned(),
        }
    }
}

/// How far off a value in `unit` may be, and who says so: by the accuracy `declared`, or for `None` by the spread of an average.
#[must_use]
pub fn uncertainty_words(plus_minus: f64, declared: Option<Accuracy>, unit: &str) -> String {
    let from = declared.map_or_else(|| AVERAGED.to_owned(), |accuracy| UncertaintyFrom::Declared(accuracy).words(unit));
    format!("± {}: {from}", size_text(plus_minus, unit))
}

/// How large an uncertainty or a part of one is, in `unit`: `2 mV`, without zeros at its end.
fn size_text(size: f64, unit: &str) -> String {
    trimmed(&LaneDigits::of_value(size, crate::DIGITS, unit).value_text(size, unit))
}

/// `number` with at most six digits after the point, without zeros at its end.
fn shortest(number: f64) -> String {
    let text = format!("{number:.6}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// `text` of a fixed number of digits without the zeros that end its decimals: `0.002 V` for `0.00200000000 V`.
fn trimmed(text: &str) -> String {
    let text = text.trim();
    let (number, unit) = text.split_once(' ').map_or((text, None), |(number, unit)| (number, Some(unit)));
    let number = if number.contains('.') {
        number.trim_end_matches(['0', '\u{2009}']).trim_end_matches('.')
    } else {
        number
    };
    unit.map_or_else(|| number.to_owned(), |unit| format!("{number} {unit}"))
}

/// The accuracy the API of `source` declares for the item.
// TODO(TL-387): read `ww_self::Meta::accuracy` of the item and of its field here, once wire_weaver has it
pub(crate) const fn declared(_source: &DeviceSource) -> Option<Accuracy> {
    None
}

/// The relation of a series of deviations to the means `of` that the same `run` holds.
#[must_use]
pub fn spread_relation(run: RunId, of: TrackId) -> RelationDefOwned {
    RelationDefOwned {
        name: SPREAD.to_owned(),
        target: Some(RelationTarget { run: run.record, track: ww_tape::TrackId::new(of.0) }),
        values: RelationValues::None,
        monotone: false,
        index: RelationIndex::None,
    }
}

/// The track whose means the deviations on the track `def` belong to; `None` for any other track.
#[must_use]
pub fn spread_of(def: &TrackDefOwned) -> Option<TrackId> {
    let tie = def
        .relations
        .iter()
        .find(|relation| relation.name == SPREAD && relation.values == RelationValues::None)?;
    tie.target.as_ref().map(|target| TrackId(target.track.get()))
}

/// Each track of means of the run `described`, with the track that holds their deviations.
#[must_use]
pub fn spreads(described: &Described) -> BTreeMap<TrackId, TrackId> {
    let tied = described.tracks.values().filter_map(|def| Some((spread_of(def)?, track_def_id(def))));
    tied.filter(|(of, _)| described.track_by_id(*of).is_some()).collect()
}

/// `number` with how far off it may be, in `unit`: `1.204 ± 0.003 V`. Both stand in one prefix, and no decimal is written
/// that the uncertainty does not reach.
#[must_use]
pub fn with_uncertainty(number: f64, plus_minus: f64, unit: &str) -> String {
    let largest = number.abs().max(plus_minus);
    let digits = if plus_minus > 0.0 {
        LaneDigits::of_value_to(largest, DIGITS_MAX, plus_minus, unit)
    } else {
        LaneDigits::of_value(largest, crate::DIGITS, unit)
    };
    let (number, plus_minus) = (digits.value_text(number, unit), digits.value_text(plus_minus, unit));
    let (number, plus_minus) = (number.trim(), plus_minus.trim());
    // the unit is written once, behind both
    let alone = match (number.split_once(' '), plus_minus.split_once(' ')) {
        (Some((alone, one)), Some((_, other))) if one == other => alone,
        _ => number,
    };
    format!("{alone} ± {plus_minus}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_is_written_to_the_digits_its_uncertainty_reaches() {
        assert_eq!(with_uncertainty(1.204_17, 0.003, "V"), "1.204 ± 0.003 V");
        assert_eq!(with_uncertainty(0.012_34, 0.000_2, "A"), "12.3 ± 0.2 mA", "in one prefix");
        assert_eq!(with_uncertainty(5.0, 0.26, ""), "5.0 ± 0.3", "a plain number");
    }

    #[test]
    fn a_declared_accuracy_grows_with_the_reading() {
        let accuracy = Accuracy { of_reading: 0.001, fixed: 0.002 };
        let off = accuracy.of(-3.0).expect("both parts are sizes");
        assert!((off - 0.005).abs() < 1e-12, "{off}");
        assert_eq!(Accuracy { fixed: f64::NAN, ..accuracy }.of(1.0), None, "nothing is made up");
        assert_eq!(Accuracy { of_reading: -0.1, ..accuracy }.of(1.0), None);
        assert_eq!(accuracy.of(f64::INFINITY), None);
    }

    #[test]
    fn a_source_is_told_with_its_numbers() {
        let declared = UncertaintyFrom::Declared(Accuracy { of_reading: 0.001, fixed: 0.002 });
        assert_eq!(declared.words("V"), "The accuracy the device declares: 0.1 % of the reading + 2 mV");
        assert!(UncertaintyFrom::Spread(TrackId(1)).words("V").contains("standard deviation"));
    }

    #[test]
    fn a_relation_names_the_means_of_its_own_run() {
        let run = RunId { record: [3; 16], nonce: 4 };
        let relation = spread_relation(run, TrackId(7));
        let target = relation.target.expect("it names a track");
        assert_eq!((target.run, target.track.get()), ([3; 16], 7));
    }
}
