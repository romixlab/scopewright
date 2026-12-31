//! Which gear, unit and encoder explain how far a number went.

use crate::units::{Meant, Sort, meant};
use sw_poses_api::{MoveKnown, OTHER_RATIOS_MAX, PoseUnit};
use ww_si::Count;
use ww_si::units::Code;

/// Common gears, each with how unusual it is.
const GEARS: [(f64, f64); 39] = [
    (1.0, 0.0),
    (10.0, 0.0),
    (50.0, 0.0),
    (100.0, 0.0),
    (2.0, 0.15),
    (3.0, 0.15),
    (4.0, 0.15),
    (5.0, 0.15),
    (20.0, 0.15),
    (25.0, 0.15),
    (30.0, 0.15),
    (40.0, 0.15),
    (80.0, 0.15),
    (6.0, 0.4),
    (7.0, 0.4),
    (8.0, 0.4),
    (9.0, 0.4),
    (12.0, 0.4),
    (15.0, 0.4),
    (16.0, 0.4),
    (18.0, 0.4),
    (24.0, 0.4),
    (28.0, 0.4),
    (32.0, 0.4),
    (35.0, 0.4),
    (36.0, 0.4),
    (45.0, 0.4),
    (48.0, 0.4),
    (60.0, 0.4),
    (64.0, 0.4),
    (70.0, 0.4),
    (90.0, 0.4),
    (101.0, 0.4),
    (120.0, 0.4),
    (121.0, 0.4),
    (150.0, 0.4),
    (160.0, 0.4),
    (200.0, 0.4),
    (300.0, 0.4),
];

/// Common encoders by their counts of a turn, each with how unusual it is.
const ENCODERS: [(u32, f64); 11] = [
    (4_096, 0.0),
    (16_384, 0.05),
    (1_024, 0.1),
    (2_048, 0.1),
    (8_192, 0.1),
    (65_536, 0.15),
    (131_072, 0.2),
    (1_000, 0.4),
    (2_000, 0.4),
    (4_000, 0.4),
    (10_000, 0.4),
];

/// What a gear that is not a common one costs: more than any common one within the tolerance.
const UNCOMMON: f64 = 2.0;
/// What a guess of the unit costs.
const GUESSED_UNIT: f64 = 0.5;
/// What it costs to take whole numbers for something else than counts.
const WHOLE_NOT_COUNTS: f64 = 0.6;
/// Another gear that costs at most this much more is told too.
const AS_WELL: f64 = 0.35;

/// How the numbers of a track may be meant.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Meaning {
    /// The unit a binding has to give; `None` where the track tells it.
    pub(super) unit: Option<PoseUnit>,
    /// The counts of a turn, for a number in counts.
    pub(super) per_turn: Option<Count<Code, u32>>,
    /// Radians or metres for a number of 1.
    pub(super) one: f64,
    /// Whether the unit is a guess.
    pub(super) is_unit_guessed: bool,
    /// Whether the counts of a turn are a guess.
    pub(super) are_counts_guessed: bool,
    /// How unusual it is.
    cost: f64,
}

/// A meaning and a gear that explain a way.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Fit {
    /// How the numbers are meant.
    pub(super) meaning: Meaning,
    /// Turns of the motor for one of the joint.
    pub(super) ratio: f64,
    /// The same as the way gives it.
    pub(super) measured: f64,
    /// Whether the ratio is a common gear.
    pub(super) is_common: bool,
    /// Other common gears that explain it about as well.
    pub(super) others: Vec<f64>,
    /// How badly it fits; 0 the best.
    pub(super) cost: f64,
}

/// How far off a move of this kind may be, as a share; `None` for a kind of a later version.
pub(super) const fn tolerance(known: MoveKnown) -> Option<f64> {
    match known {
        MoveKnown::About => Some(0.15),
        MoveKnown::Exactly => Some(0.02),
        MoveKnown::Unknown(_) => None,
    }
}

/// How the numbers of a track that tells the unit `told`, empty for none, may be meant for a joint that takes `sort`. None where
/// they are something else, such as volts.
pub(super) fn meanings(told: &str, is_whole: bool, (sort, per_turn): (Sort, Option<Count<Code, u32>>)) -> Vec<Meaning> {
    let of = |unit: Option<PoseUnit>, per_turn, cost| {
        let Meant { sort: own, one } = meant(told, unit, per_turn).ok()?;
        let meaning = Meaning {
            unit,
            per_turn,
            one,
            is_unit_guessed: false,
            are_counts_guessed: false,
            cost,
        };
        (own == sort).then_some(meaning)
    };
    if let Some(known) = of(None, None, 0.0) {
        return vec![known];
    }
    if !told.is_empty() {
        return counted(per_turn, |per_turn, cost| of(None, Some(per_turn), cost));
    }
    let units: &[(PoseUnit, f64)] = match sort {
        Sort::Angle => &[(PoseUnit::Radian, 0.0), (PoseUnit::Degree, 0.05), (PoseUnit::Turn, 0.05)],
        Sort::Length => &[(PoseUnit::Millimetre, 0.0), (PoseUnit::Metre, 0.05)],
    };
    let more = if is_whole && sort == Sort::Angle { WHOLE_NOT_COUNTS } else { 0.0 };
    let plain = units.iter().filter_map(|(unit, cost)| of(Some(*unit), None, cost + more + GUESSED_UNIT));
    let mut all: Vec<Meaning> = plain.map(|meaning| Meaning { is_unit_guessed: true, ..meaning }).collect();
    if is_whole {
        let is_unit_guessed = per_turn.is_none();
        let cost_of_guess = if is_unit_guessed { GUESSED_UNIT } else { 0.0 };
        let counts = counted(per_turn, |per_turn, cost| of(Some(PoseUnit::Count), Some(per_turn), cost + cost_of_guess));
        all.extend(counts.into_iter().map(|meaning| Meaning { is_unit_guessed, ..meaning }));
    }
    all
}

/// A meaning for the counts of a turn that are known, or for each common encoder.
fn counted(known: Option<Count<Code, u32>>, of: impl Fn(Count<Code, u32>, f64) -> Option<Meaning>) -> Vec<Meaning> {
    if let Some(known) = known {
        return of(known, 0.0).into_iter().collect();
    }
    let guesses = ENCODERS.iter().filter_map(|(counts, cost)| of(Count::new(*counts), *cost));
    guesses.map(|meaning| Meaning { are_counts_guessed: true, ..meaning }).collect()
}

/// The meaning and the gear that explain best that a number went `way` while the joint went `by`, both above 0, `by` within
/// `tolerance`. `None` where nothing does.
pub(super) fn fit(meanings: &[Meaning], way: f64, (by, tolerance): (f64, f64)) -> Option<Fit> {
    let fits = meanings.iter().filter_map(|meaning| geared(*meaning, way * meaning.one / by, tolerance));
    fits.min_by(|one, other| one.cost.total_cmp(&other.cost))
}

/// The best gear for `measured`, or `measured` itself where no common one is near.
fn geared(meaning: Meaning, measured: f64, tolerance: f64) -> Option<Fit> {
    if !(measured.is_finite() && measured > 0.0) {
        return None;
    }
    let near = GEARS.iter().filter_map(|(gear, unusual)| {
        let off = (measured / gear).max(gear / measured) - 1.0;
        (off <= tolerance).then_some((*gear, off / tolerance + unusual))
    });
    let mut near: Vec<(f64, f64)> = near.collect();
    near.sort_by(|one, other| one.1.total_cmp(&other.1));
    let Some((ratio, cost)) = near.first().copied() else {
        return Some(Fit {
            meaning,
            ratio: rounded(measured),
            measured,
            is_common: false,
            others: Vec::new(),
            cost: UNCOMMON + meaning.cost,
        });
    };
    let others = near.iter().skip(1).filter(|(_, own)| own - cost <= AS_WELL).map(|(gear, _)| *gear);
    Some(Fit {
        meaning,
        ratio,
        measured,
        is_common: true,
        others: others.take(OTHER_RATIOS_MAX).collect(),
        cost: cost + meaning.cost,
    })
}

/// `number`, which is above 0, with three digits that count: a move by hand says no more.
fn rounded(number: f64) -> f64 {
    let mut one = 1.0;
    while number / one >= 1_000.0 {
        one *= 10.0;
    }
    while number / one < 100.0 && one > 1e-9 {
        one /= 10.0;
    }
    let rounded = (number / one).round() * one;
    if rounded > 0.0 { rounded } else { number }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::f64::consts::{FRAC_PI_2, TAU};

    const ANGLE: (Sort, Option<Count<Code, u32>>) = (Sort::Angle, None);

    fn best(meanings: &[Meaning], way: f64, tolerance: f64) -> Fit {
        fit(meanings, way, (FRAC_PI_2, tolerance)).expect("something explains it")
    }

    #[test]
    fn a_move_by_eye_gives_the_common_gear() {
        for gear in [1.0, 5.0, 10.0, 20.0, 50.0, 100.0] {
            for off in [0.97, 1.0, 1.03] {
                let found = best(&meanings("rad", false, ANGLE), gear * off * FRAC_PI_2, 0.15);
                assert_eq!(found.ratio, gear, "{found:?} for {gear} times {off}");
            }
        }
        let between = best(&meanings("rad", false, ANGLE), 9.4 * FRAC_PI_2, 0.15);
        assert_eq!((between.ratio, between.others), (10.0, vec![9.0]), "either may be it");
    }

    #[test]
    fn an_exact_move_gives_a_gear_that_is_not_common() {
        let found = best(&meanings("rad", false, ANGLE), 13.7123 * FRAC_PI_2, 0.02);
        assert!(!found.is_common, "{found:?}");
        assert!((found.ratio - 13.7).abs() < 1e-9, "{found:?}");
    }

    #[test]
    fn counts_give_the_motion_whatever_the_encoder_is() {
        for (encoder, gear) in [(4_096.0, 50.0), (16_384.0, 10.0), (1_024.0, 1.0), (8_192.0, 100.0), (2_048.0, 5.0)] {
            for off in [0.97, 1.0, 1.03] {
                let of_joint = encoder * gear;
                let found = best(&meanings("", true, ANGLE), of_joint * off / 4.0, 0.15);
                let own = TAU / found.meaning.one * found.ratio;
                assert!((own / of_joint - 1.0).abs() < 1e-9, "{found:?} for {encoder} times {gear} times {off}");
                assert!(found.meaning.are_counts_guessed, "nobody said the encoder");
            }
        }
    }

    #[test]
    fn known_counts_are_no_guess() {
        let of_track = meanings("count", true, (Sort::Angle, Some(Count::new(4_000))));
        let found = best(&of_track, 4_000.0 * 9.0 / 4.0, 0.02);
        assert_eq!((found.ratio, found.meaning.unit), (9.0, None), "the track tells that they are counts");
        assert!(!found.meaning.are_counts_guessed && !found.meaning.is_unit_guessed, "{found:?}");
    }

    #[test]
    fn a_unit_that_is_no_angle_means_nothing() {
        assert_eq!(meanings("A", false, ANGLE), Vec::new());
        assert_eq!(meanings("mm", false, ANGLE), Vec::new());
        assert_eq!(meanings("rad", false, (Sort::Length, None)), Vec::new());
    }
}
