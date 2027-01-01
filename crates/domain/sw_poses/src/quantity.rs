//! What numbers count in, one unit in another: forces, torques, temperatures by their prefix, angles, lengths and their rates by
//! what they are.

use crate::units::{Sort, one_of};
use sw_poses_api::NoValue;

/// The unit of a force in the scale of the arrows.
pub(crate) const NEWTON: &str = "N";
/// The unit of a torque there.
pub(crate) const NEWTON_METRE: &str = "Nm";

/// The prefixes a symbol may begin with.
const PREFIXES: [(&str, f64); 8] = [
    ("n", 1e-9),
    ("µ", 1e-6),
    ("μ", 1e-6),
    ("u", 1e-6),
    ("m", 1e-3),
    ("k", 1e3),
    ("M", 1e6),
    ("G", 1e9),
];

/// `symbol` without the signs between its parts: "N·m" and "N m" are "Nm".
fn plain(symbol: &str) -> String {
    symbol.chars().filter(|letter| !matches!(letter, '·' | '⋅' | '*' | ' ')).collect()
}

/// `symbol` split into the size of its prefix and the rest, in each way it can be read. "min" is no thousandth of an inch.
fn readings(symbol: &str) -> impl Iterator<Item = (f64, &str)> {
    let prefixed = PREFIXES.iter().filter_map(move |(prefix, size)| {
        let rest = symbol.strip_prefix(prefix)?;
        (!rest.is_empty() && rest != "in").then_some((*size, rest))
    });
    core::iter::once((1.0, symbol)).chain(prefixed)
}

/// The seconds of the times a rate is told by.
const TIMES: [(&str, f64); 4] = [("s", 1.0), ("ms", 1e-3), ("min", 60.0), ("h", 3_600.0)];

/// What `symbol` is as an angle or a length, or as how fast one changes: what it measures, whether by time, and how many radians
/// or metres, a second for a rate.
fn moved(symbol: &str) -> Option<((Sort, bool), f64)> {
    let symbol = if symbol == "rpm" { "rev/min" } else { symbol };
    let Some((way, time)) = symbol.split_once('/') else {
        let (sort, one) = one_of(symbol)?;
        return Some(((sort, false), one));
    };
    let (sort, one) = one_of(way)?;
    let (_, seconds) = TIMES.iter().find(|(name, _)| *name == time)?;
    Some(((sort, true), one / seconds))
}

/// How many of `wanted` one of `told` is; `None` where the two are no units of one kind.
pub(crate) fn factor(told: &str, wanted: &str) -> Option<f64> {
    let (told, wanted) = (plain(told), plain(wanted));
    if told == wanted {
        return Some(1.0);
    }
    let by_prefix = readings(&told).find_map(|(size, rest)| {
        let (other, _) = readings(&wanted).find(|(_, other)| *other == rest)?;
        Some(size / other)
    });
    by_prefix.or_else(|| {
        let ((kind, one), (other_kind, other)) = (moved(&told)?, moved(&wanted)?);
        (kind == other_kind).then_some(one / other)
    })
}

/// How many of `wanted` one of a number is whose track tells the unit `told` and whose binding gives `given`, each empty for none.
/// The unit of the track holds.
///
/// # Errors
///
/// Why the number is none of `wanted`. A number without a unit is never guessed.
pub(crate) fn times((told, given): (&str, &str), wanted: &str) -> Result<f64, NoValue> {
    match (told, given) {
        ("", "") => Err(NoValue::NoUnit),
        ("", given) => factor(given, wanted).ok_or(NoValue::OtherUnit),
        (told, _) => factor(told, wanted).ok_or(NoValue::OtherUnit),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[track_caller]
    fn is(told: &str, wanted: &str, times: f64) {
        let factor = factor(told, wanted).expect("units of one kind");
        assert!((factor / times - 1.0).abs() < 1e-12, "{told} in {wanted} is {factor}");
    }

    #[test]
    fn a_prefix_converts_and_another_unit_does_not() {
        is("N", NEWTON, 1.0);
        is("kN", NEWTON, 1e3);
        is("mN·m", NEWTON_METRE, 1e-3);
        is("N m", NEWTON_METRE, 1.0);
        is("m°C", "°C", 1e-3);
        is("A", "mA", 1e3);
        is("kA", "mA", 1e6);
        for (told, wanted) in [("Nm", NEWTON), ("V", NEWTON), ("min", "in"), ("K", "°C"), ("nm", NEWTON_METRE)] {
            assert_eq!(factor(told, wanted), None, "{told} is no {wanted}");
        }
    }

    #[test]
    fn angles_lengths_and_their_rates_convert() {
        is("rev", "°", 360.0);
        is("turn", "rad", core::f64::consts::TAU);
        is("mm", "m", 1e-3);
        is("in", "mm", 25.4);
        is("°/s", "rad/s", core::f64::consts::PI / 180.0);
        is("rev/min", "°/s", 6.0);
        is("rpm", "rev/s", 1.0 / 60.0);
        is("mm/s", "m/min", 0.06);
        for (told, wanted) in [("rad", "m"), ("rad", "rad/s"), ("rev/s", "m/s"), ("code", "rad"), ("m/K", "m/s")] {
            assert_eq!(factor(told, wanted), None, "{told} is no {wanted}");
        }
    }

    #[test]
    fn a_number_without_a_unit_is_never_guessed() {
        assert_eq!(times(("", ""), NEWTON), Err(NoValue::NoUnit));
        assert_eq!(times(("", "kN"), NEWTON), Ok(1e3));
        assert_eq!(times(("N", "kN"), NEWTON), Ok(1.0), "the unit of the track holds");
        assert_eq!(times(("V", "N"), NEWTON), Err(NoValue::OtherUnit));
    }
}
