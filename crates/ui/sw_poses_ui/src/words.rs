//! Values, ages and reasons as a person reads them.

use sw_api_types::SessionSpan;
use sw_poses_api::{JointValue, NoValue, PoseUnit, Sure};
use ww_si::Nanos;

/// `value` with its unit; an angle in degrees, a length in millimetres.
pub(crate) fn amount(value: JointValue) -> String {
    match value {
        JointValue::Angle(angle) => format!("{}°", rounded(angle.get().to_degrees())),
        JointValue::Length(length) => format!("{} mm", rounded(length.get() * 1_000.0)),
        JointValue::Unknown(_) => "of a later version".to_owned(),
    }
}

/// `number` to a tenth, without a minus before a 0.
fn rounded(number: f64) -> String {
    let text = format!("{number:.1}");
    if text == "-0.0" { "0.0".to_owned() } else { text }
}

/// How long `span` is, to about three digits.
pub(crate) fn span(span: SessionSpan) -> String {
    error(Nanos::new(span.get().unsigned_abs()))
}

/// How far a clock may be off, in the unit that suits it.
pub(crate) fn error(error: Nanos<u64>) -> String {
    let count = error.get();
    const UNITS: [(u64, &str); 4] = [(60_000_000_000, "min"), (1_000_000_000, "s"), (1_000_000, "ms"), (1_000, "µs")];
    let Some((one, unit)) = UNITS.into_iter().find(|(one, _)| count >= *one) else {
        return format!("{count} ns");
    };
    let tenths = count / (one / 10);
    let (whole, rest) = (tenths / 10, tenths % 10);
    if whole >= 10 || rest == 0 {
        format!("{whole} {unit}")
    } else {
        format!("{whole}.{rest} {unit}")
    }
}

/// Why a joint or the base has no value, as a sentence without its end.
// spirit-level: allow(function-complexity) one sentence per reason, a split would scatter them
pub(crate) const fn why(why: NoValue) -> &'static str {
    match why {
        NoValue::NoTrack => "the project has no such track",
        NoValue::NoNumber => "the track has no such number",
        NoValue::BeforeFirst => "the first sample comes later",
        NoValue::Gap => "samples are missing here",
        NoValue::Ended => "the recording ended before",
        NoValue::Unreadable => "the track does not read",
        NoValue::NoUnit => "the track says no unit: choose one",
        NoValue::OtherUnit => "the track counts in another unit than the one chosen",
        NoValue::WrongKind => "the number is not what this joint takes",
        NoValue::NoJoint => "the robot has no such joint",
        NoValue::Absurd => "the number is larger than any robot",
        NoValue::ZeroLength => "the orientation has the length 0",
        NoValue::Unknown(_) => "for a reason of a later version",
    }
}

/// The units of a number that turns a joint, each as it is shown.
pub(crate) const ANGLES: [(PoseUnit, &str); 5] = [
    (PoseUnit::Degree, "°"),
    (PoseUnit::Radian, "rad"),
    (PoseUnit::Milliradian, "mrad"),
    (PoseUnit::Turn, "turns"),
    (PoseUnit::Count, "counts"),
];
/// The units of a number that slides a joint.
pub(crate) const LENGTHS: [(PoseUnit, &str); 4] = [
    (PoseUnit::Millimetre, "mm"),
    (PoseUnit::Centimetre, "cm"),
    (PoseUnit::Metre, "m"),
    (PoseUnit::Inch, "in"),
];

/// How `unit` is shown.
pub(crate) fn unit(unit: PoseUnit) -> &'static str {
    let all = ANGLES.iter().chain(&LENGTHS);
    all.into_iter().find(|(own, _)| *own == unit).map_or("of a later version", |(_, text)| text)
}

/// `number` with at most three digits after the point.
pub(crate) fn number(number: f64) -> String {
    let text = format!("{number:.3}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" { "0".to_owned() } else { text.to_owned() }
}

/// `number` of `unit`: `90°`, `12.5 mm`.
pub(crate) fn with_unit(number: f64, unit: PoseUnit) -> String {
    let gap = if unit == PoseUnit::Degree { "" } else { " " };
    format!("{}{gap}{}", self::number(number), self::unit(unit))
}

/// How sure a proposal is.
pub(crate) const fn sure(sure: Sure) -> &'static str {
    match sure {
        Sure::Sure => "sure",
        Sure::Likely => "likely",
        Sure::Guess => "a guess",
        Sure::Unknown(_) => "of a later version",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_poses_api::{PoseAngle, PoseLength};

    #[test]
    fn an_age_is_told_in_the_unit_that_suits_it() {
        let told = |count| span(SessionSpan::new(count));
        assert_eq!(told(0), "0 ns");
        assert_eq!(told(42_000_000), "42 ms");
        assert_eq!(told(42_900_000), "42 ms");
        assert_eq!(told(1_250_000), "1.2 ms");
        assert_eq!(told(250_000), "250 µs");
        assert_eq!(told(1_500_000_000), "1.5 s");
        assert_eq!(told(600_000_000_000), "10 min");
    }

    #[test]
    fn a_number_ends_with_its_last_digit() {
        assert_eq!(number(50.0), "50");
        assert_eq!(number(-0.0001), "0");
        assert_eq!(with_unit(-12.25, PoseUnit::Degree), "-12.25°");
        assert_eq!(with_unit(100.0, PoseUnit::Millimetre), "100 mm");
    }

    #[test]
    fn a_value_has_its_unit_and_no_minus_before_0() {
        assert_eq!(amount(JointValue::Angle(PoseAngle::bounded(core::f64::consts::FRAC_PI_2))), "90.0°");
        assert_eq!(amount(JointValue::Length(PoseLength::bounded(0.2))), "200.0 mm");
        assert_eq!(amount(JointValue::Angle(PoseAngle::bounded(-1e-9))), "0.0°");
    }
}
