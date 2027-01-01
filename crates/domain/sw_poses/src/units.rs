//! What the numbers of a track count in, and what they are as an angle or a length.

use sw_poses_api::{NoValue, PoseAmount, PoseUnit};
use ww_si::Count;
use ww_si::units::Code;

/// What a joint takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    /// An angle, in radians.
    Angle,
    /// A length, in metres.
    Length,
}

/// The units, each with its word in the text of a pose set.
pub(crate) const UNITS: [(&str, PoseUnit); 9] = [
    ("rad", PoseUnit::Radian),
    ("mrad", PoseUnit::Milliradian),
    ("deg", PoseUnit::Degree),
    ("rev", PoseUnit::Turn),
    ("count", PoseUnit::Count),
    ("m", PoseUnit::Metre),
    ("cm", PoseUnit::Centimetre),
    ("mm", PoseUnit::Millimetre),
    ("in", PoseUnit::Inch),
];

/// Units that differ by a prefix only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Family {
    Radian,
    Degree,
    Turn,
    Count,
    Metre,
    Inch,
}

/// What a number counts in: `scale` times the unit of `family`.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Scale {
    family: Family,
    scale: f64,
}

impl Family {
    /// What one of it is in radians or metres; `None` for counts, which need the counts of a turn.
    const fn one(self) -> Option<(Sort, f64)> {
        Some(match self {
            Self::Radian => (Sort::Angle, 1.0),
            Self::Degree => (Sort::Angle, core::f64::consts::PI / 180.0),
            Self::Turn => (Sort::Angle, core::f64::consts::TAU),
            Self::Metre => (Sort::Length, 1.0),
            Self::Inch => (Sort::Length, 0.0254),
            Self::Count => return None,
        })
    }

    /// Whether a prefix may stand before its symbol. "min" is no thousandth of an inch.
    const fn takes_prefix(self) -> bool {
        matches!(self, Self::Radian | Self::Degree | Self::Turn | Self::Metre)
    }
}

impl Scale {
    /// `None` for a unit of a later version.
    const fn of(unit: PoseUnit) -> Option<Self> {
        let (family, scale) = match unit {
            PoseUnit::Radian => (Family::Radian, 1.0),
            PoseUnit::Milliradian => (Family::Radian, 1e-3),
            PoseUnit::Degree => (Family::Degree, 1.0),
            PoseUnit::Turn => (Family::Turn, 1.0),
            PoseUnit::Count => (Family::Count, 1.0),
            PoseUnit::Metre => (Family::Metre, 1.0),
            PoseUnit::Centimetre => (Family::Metre, 1e-2),
            PoseUnit::Millimetre => (Family::Metre, 1e-3),
            PoseUnit::Inch => (Family::Inch, 1.0),
            PoseUnit::Unknown(_) => return None,
        };
        Some(Self { family, scale })
    }

    /// The unit a track tells by `symbol`; `None` for one that is no angle, no length and no count.
    fn told(symbol: &str) -> Option<Self> {
        if let Some(family) = family(symbol) {
            return Some(Self { family, scale: 1.0 });
        }
        let prefixes = [
            ("n", 1e-9),
            ("µ", 1e-6),
            ("μ", 1e-6),
            ("u", 1e-6),
            ("m", 1e-3),
            ("c", 1e-2),
            ("d", 1e-1),
            ("k", 1e3),
        ];
        prefixes.iter().find_map(|(prefix, scale)| {
            let family = family(symbol.strip_prefix(prefix)?).filter(|family| family.takes_prefix())?;
            Some(Self { family, scale: *scale })
        })
    }
}

fn family(symbol: &str) -> Option<Family> {
    Some(match symbol {
        "rad" => Family::Radian,
        "°" | "deg" => Family::Degree,
        "rev" | "turn" | "turns" => Family::Turn,
        "count" | "counts" | "code" => Family::Count,
        "m" => Family::Metre,
        "in" => Family::Inch,
        _ => return None,
    })
}

/// How the numbers of a track become radians or metres.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Meant {
    /// What they are.
    pub(crate) sort: Sort,
    /// Radians or metres for a number of 1.
    pub(crate) one: f64,
}

/// What numbers are whose track tells the unit `told`, empty for none, and whose binding gives `given` and the counts of a
/// turn. The unit of the track holds: a binding that gives another is wrong, and is told so.
///
/// # Errors
///
/// Why they are no angle and no length.
pub(crate) fn meant(told: &str, given: Option<PoseUnit>, per_turn: Option<Count<Code, u32>>) -> Result<Meant, NoValue> {
    let given = given.map(|unit| Scale::of(unit).ok_or(NoValue::OtherUnit)).transpose()?;
    let scale = match (told, given) {
        ("", None) => return Err(NoValue::NoUnit),
        ("", Some(given)) => given,
        (told, None) => Scale::told(told).ok_or(NoValue::WrongKind)?,
        (told, Some(given)) => Scale::told(told).filter(|told| told.family == given.family).ok_or(NoValue::OtherUnit)?,
    };
    let (sort, one) = match scale.family.one() {
        Some(one) => one,
        None => {
            let per_turn = per_turn.filter(|counts| counts.get() > 0).ok_or(NoValue::NoUnit)?;
            (Sort::Angle, core::f64::consts::TAU / f64::from(per_turn.get()))
        }
    };
    Ok(Meant { sort, one: one * scale.scale })
}

/// What one of the unit that a track tells by `symbol` is in radians or metres; `None` for counts, and for what is no angle and no
/// length.
pub(crate) fn one_of(symbol: &str) -> Option<(Sort, f64)> {
    let told = Scale::told(symbol)?;
    let (sort, one) = told.family.one()?;
    Some((sort, one * told.scale))
}

/// What `unit` measures; counts are an angle. `None` for a unit of a later version.
pub(crate) fn sort_of(unit: PoseUnit) -> Option<Sort> {
    Some(Scale::of(unit)?.family.one().map_or(Sort::Angle, |(sort, _)| sort))
}

/// Why no number of a track that tells the unit `told` moves a joint that takes `takes`; `None` where one may, or the track tells
/// none. An angle or a length in any unit is converted by it.
#[must_use]
pub fn other_dimension(told: &str, takes: Sort) -> Option<String> {
    let own = Scale::told(told).map(|scale| scale.family.one().map_or(Sort::Angle, |(sort, _)| sort));
    if told.is_empty() || own == Some(takes) {
        return None;
    }
    let wants = match takes {
        Sort::Angle => "this joint turns and takes an angle",
        Sort::Length => "this joint slides and takes a length",
    };
    Some(format!("the track counts in {told}, and {wants}"))
}

/// `amount` in radians or metres, for a joint that takes `sort`. A 0 is the same in every unit.
///
/// # Errors
///
/// It is of the other sort, or in counts.
pub(crate) fn amount(amount: PoseAmount, sort: Sort) -> Result<f64, NoValue> {
    if amount.number == 0.0 {
        return Ok(0.0);
    }
    let scale = Scale::of(amount.unit).ok_or(NoValue::WrongKind)?;
    let (_, one) = scale.family.one().filter(|(own, _)| *own == sort).ok_or(NoValue::WrongKind)?;
    Ok(amount.number * one * scale.scale)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(meant: Result<Meant, NoValue>, sort: Sort, one: f64) {
        let meant = meant.expect("an angle or a length");
        assert_eq!(meant.sort, sort);
        assert!((meant.one - one).abs() < 1e-12, "{} is not {one}", meant.one);
    }

    #[test]
    fn a_track_tells_its_unit_with_a_prefix() {
        near(meant("mrad", None, None), Sort::Angle, 1e-3);
        near(meant("°", None, None), Sort::Angle, core::f64::consts::PI / 180.0);
        near(meant("mm", None, None), Sort::Length, 1e-3);
        near(meant("m", None, None), Sort::Length, 1.0);
        near(meant("in", None, None), Sort::Length, 0.0254);
        assert_eq!(meant("min", None, None), Err(NoValue::WrongKind), "minutes are no inches");
        assert_eq!(meant("V", None, None), Err(NoValue::WrongKind));
    }

    #[test]
    fn the_unit_of_the_track_holds() {
        near(meant("mm", Some(PoseUnit::Metre), None), Sort::Length, 1e-3);
        assert_eq!(meant("rad", Some(PoseUnit::Degree), None), Err(NoValue::OtherUnit));
        near(meant("", Some(PoseUnit::Turn), None), Sort::Angle, core::f64::consts::TAU);
        assert_eq!(meant("", None, None), Err(NoValue::NoUnit), "a number without a unit is never guessed");
    }

    #[test]
    fn a_track_of_degrees_or_turns_is_converted_by_its_unit() {
        near(meant("°", None, None), Sort::Angle, core::f64::consts::PI / 180.0);
        near(meant("deg", None, None), Sort::Angle, core::f64::consts::PI / 180.0);
        near(meant("rev", None, None), Sort::Angle, core::f64::consts::TAU);
        for told in ["", "°", "rev", "mrad", "code"] {
            assert_eq!(other_dimension(told, Sort::Angle), None, "{told}");
        }
        assert_eq!(other_dimension("mm", Sort::Length), None);
    }

    #[test]
    fn a_track_of_another_dimension_is_refused_with_the_reason() {
        let angle = |told: &str| other_dimension(told, Sort::Angle).expect("no angle");
        assert_eq!(angle("V"), "the track counts in V, and this joint turns and takes an angle");
        assert_eq!(angle("mm"), "the track counts in mm, and this joint turns and takes an angle");
        assert_eq!(angle("rad/s"), "the track counts in rad/s, and this joint turns and takes an angle");
        let length = other_dimension("°", Sort::Length).expect("no length");
        assert_eq!(length, "the track counts in °, and this joint slides and takes a length");
    }

    #[test]
    fn counts_need_the_counts_of_a_turn() {
        assert_eq!(meant("", Some(PoseUnit::Count), None), Err(NoValue::NoUnit));
        near(
            meant("", Some(PoseUnit::Count), Some(Count::new(4096))),
            Sort::Angle,
            core::f64::consts::TAU / 4096.0,
        );
        near(meant("code", None, Some(Count::new(100))), Sort::Angle, core::f64::consts::TAU / 100.0);
    }

    #[test]
    fn a_zero_is_of_the_sort_of_its_joint() {
        let quarter = PoseAmount { number: 90.0, unit: PoseUnit::Degree };
        assert!((amount(quarter, Sort::Angle).unwrap() - core::f64::consts::FRAC_PI_2).abs() < 1e-12);
        assert_eq!(amount(quarter, Sort::Length), Err(NoValue::WrongKind));
        assert_eq!(amount(PoseAmount { number: 0.0, unit: PoseUnit::Radian }, Sort::Length), Ok(0.0));
    }
}
