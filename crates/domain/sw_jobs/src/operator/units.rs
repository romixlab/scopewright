//! The unit of what an operator computes (TL-283): volts times amperes are watts, a current over time a charge.
//!
//! The units of `ww_si` say which quantity a product or a quotient is; the named unit of that quantity is taken where
//! there is one. Else the result's unit is made of both, `V²` or `V/s`. Values in mV or µA are brought to the unit itself
//! by a gain, so that mV times A reads in watts.

use super::Operator;
use eventfull_field::{named_unit, unit_symbol, without_ratios};
use sw_producers::computed::Gains;
use sw_script::decimal::{kind_of, named};
use sw_session::unit_of;
use ww_quantity::{Dim, DimOwned, DynUnit, parse_quantity, same_quantity};
use ww_tape::TypeRefOwned;

/// The symbols of named units that a quotient of two tracks never means, though their dimension is its own: a speed
/// over a time by a length is no dose of radiation.
const NEVER_MEANT: [&str; 2] = ["Gy", "Sv"];

/// The unit of a track's values.
#[derive(Clone, Debug)]
pub(super) struct Unit {
    /// As its track names it; `None` for plain numbers.
    own: Option<TypeRefOwned>,
    /// The unit, and how many of it a value of 1 is: 0.001 for a track in mV. `None` for a unit `ww_si` does not have.
    known: Option<(DynUnit, f64)>,
    /// How it is written after a number.
    symbol: String,
}

/// What an operator's values are in, and what brings them there.
#[derive(Clone, Debug)]
pub(super) struct Made {
    pub(super) unit: Option<TypeRefOwned>,
    pub(super) gains: Gains,
}

impl Made {
    /// Values in `unit` as they come.
    fn plain(unit: Option<TypeRefOwned>) -> Self {
        Self { unit, gains: Gains::default() }
    }
}

/// The ratio, the unit of plain numbers.
fn ratio() -> DynUnit {
    DynUnit::from_name("Ratio").expect("a unit of ww_si")
}

impl Unit {
    /// The unit a track names as `own`; `None`: its values are plain numbers.
    pub(super) fn of(own: Option<TypeRefOwned>) -> Self {
        let Some(ty) = own else {
            return Self { own: None, known: Some((ratio(), 1.0)), symbol: String::new() };
        };
        let symbol = unit_symbol(&ty);
        let known = named_unit(&ty.path).map(|unit| (unit, 1.0)).or_else(|| {
            // a track may give the symbol itself, with its prefix: "mV"
            let one = parse_quantity(&format!("1 {symbol}"), None).ok().filter(|one| one.origin.is_none())?;
            let worth = one.to_f64();
            Some((one.unit, worth))
        });
        Self {
            own: Some(ty),
            known: known.filter(|(unit, _)| counts(unit)),
            symbol,
        }
    }

    /// Seconds, what a derivative divides by and an integral multiplies with.
    fn second() -> Self {
        Self::of(Some(unit_of("Second")))
    }

    fn is_plain(&self) -> bool {
        self.symbol.is_empty()
    }

    /// What it measures, in words: "a voltage"; "a plain number" without a unit.
    fn kind(&self) -> String {
        match &self.known {
            _ if self.is_plain() => "a plain number".to_owned(),
            Some((unit, _)) => kind_of(unit),
            None => format!("a quantity in {}", self.symbol),
        }
    }
}

/// Whether values in `unit` multiply as its dimension says: a level in dB does not.
fn counts(unit: &DynUnit) -> bool {
    unit.factor().is_some() && unit.dim().is_some_and(|dim| unit.symbol().is_empty() || dim != DimOwned::from(Dim::ONE))
}

/// What `operator` makes of values in `first` and, for an operator of two tracks, `second`.
///
/// # Errors
///
/// Why the two are not added: they measure different quantities.
pub(super) fn made(operator: Operator, first: &Unit, second: Option<&Unit>) -> Result<Made, String> {
    Ok(match (operator, second) {
        (Operator::Sum(_) | Operator::Difference(_), Some(second)) => alike(first, second)?,
        (Operator::Product(_), Some(second)) => product(first, second, false),
        (Operator::Ratio(_), Some(second)) => product(first, second, true),
        (Operator::Derivative, _) if first.is_plain() => Made::plain(Some(unit_of(&per_second()))),
        (Operator::Derivative, _) => product(first, &Unit::second(), true),
        (Operator::Integral, _) => product(first, &Unit::second(), false),
        _ => Made::plain(first.own.clone()),
    })
}

/// The name of the unit of a plain number's change per second. A count per second is no frequency in hertz.
fn per_second() -> String {
    let second = DynUnit::from_name("Second").expect("a unit of ww_si");
    DynUnit::Per(Box::new(ratio()), Box::new(second)).name()
}

/// The sum or the difference of `first` and `second`, in the unit of `first`.
fn alike(first: &Unit, second: &Unit) -> Result<Made, String> {
    let unit = first.own.clone();
    if let (Some((a, worth_a)), Some((b, worth_b))) = (&first.known, &second.known)
        && same_quantity(a, b)
        && let (Some(a), Some(b)) = (a.factor(), b.factor())
    {
        return Ok(Made {
            unit,
            gains: Gains { second: (b * worth_b) / (a * worth_a), result: 1.0 },
        });
    }
    if first.symbol == second.symbol {
        return Ok(Made::plain(unit));
    }
    Err(format!(
        "This lane is {} and that one {}: only two of the same quantity are added or taken from each other.",
        first.kind(),
        second.kind()
    ))
}

/// The product of `first` and `second`, or `first` by `second` where `is_over`.
fn product(first: &Unit, second: &Unit, is_over: bool) -> Made {
    let (Some((a, worth_a)), Some((b, worth_b))) = (&first.known, &second.known) else {
        return Made::plain(joined(first, second, is_over));
    };
    let of_second = if is_over { worth_b.recip() } else { *worth_b };
    let result = |result: f64| Gains { second: 1.0, result };
    // times or by a plain number, it stays in the unit it is in
    if second.own.is_none() {
        return Made::plain(first.own.clone());
    }
    if first.own.is_none() && !is_over {
        return Made::plain(second.own.clone());
    }
    let (Some(factor_a), Some(factor_b)) = (a.factor(), b.factor()) else {
        return Made::plain(joined(first, second, is_over));
    };
    let coherent = worth_a * factor_a * of_second * if is_over { factor_b.recip() } else { factor_b };
    let dims = a.dim().zip(b.dim());
    let dim = dims.and_then(|(a, b)| if is_over { a.checked_div(&b) } else { a.checked_mul(&b) });
    if dim.as_ref().is_some_and(|dim| *dim == DimOwned::from(Dim::ONE)) {
        return Made { unit: None, gains: result(coherent) };
    }
    if let Some(unit) = dim.and_then(|dim| named(&dim)).filter(|unit| !NEVER_MEANT.contains(&unit.symbol().as_str())) {
        return Made { unit: Some(unit_of(&unit.name())), gains: result(coherent) };
    }
    Made {
        unit: Some(unit_of(&both(a, b, is_over).name())),
        gains: result(worth_a * of_second),
    }
}

/// The unit made of `a` and `b` where none has a name for it.
fn both(a: &DynUnit, b: &DynUnit, is_over: bool) -> DynUnit {
    if is_over {
        // over a ratio nothing is written
        without_ratios(DynUnit::Per(Box::new(a.clone()), Box::new(b.clone())))
    } else if a == b && matches!(a, DynUnit::Known(_)) {
        DynUnit::Pow(Box::new(a.clone()), 2)
    } else {
        without_ratios(DynUnit::Times(Box::new(a.clone()), Box::new(b.clone())))
    }
}

/// The symbols of both, where one is no unit of `ww_si`: "rpm·s"; the one where the other has none.
fn joined(first: &Unit, second: &Unit, is_over: bool) -> Option<TypeRefOwned> {
    let (a, b) = (first.symbol.as_str(), second.symbol.as_str());
    match (a.is_empty(), b.is_empty(), is_over) {
        (_, true, _) => first.own.clone(),
        (true, _, false) => second.own.clone(),
        (_, _, true) => Some(unit_of(&format!("{a}/{b}"))),
        (_, _, false) => Some(unit_of(&format!("{a}·{b}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api_types::TrackId;

    const OTHER: TrackId = TrackId(2);

    /// A track in `name`, a unit's name or its symbol; an empty one for plain numbers.
    fn unit(name: &str) -> Unit {
        Unit::of((!name.is_empty()).then(|| unit_of(name)))
    }

    /// The symbol of what `operator` makes of `first` and `second`, and the gains.
    fn of(operator: Operator, first: &str, second: &str) -> (String, Gains) {
        let made = made(operator, &unit(first), Some(&unit(second))).expect("they go together");
        (made.unit.as_ref().map(unit_symbol).unwrap_or_default(), made.gains)
    }

    fn symbol(operator: Operator, first: &str, second: &str) -> String {
        of(operator, first, second).0
    }

    #[test]
    fn a_product_and_a_ratio_take_the_unit_of_their_quantity() {
        let (times, by) = (Operator::Product(OTHER), Operator::Ratio(OTHER));
        assert_eq!(symbol(times, "Volt", "Ampere"), "W");
        assert_eq!(symbol(by, "Volt", "Ampere"), "Ω");
        assert_eq!(symbol(by, "Ampere", "Volt"), "S");
        assert_eq!(symbol(by, "Watt", "Volt"), "A");
        assert_eq!(symbol(by, "Volt", "Volt"), "", "a plain number");
        assert_eq!(symbol(times, "Volt", ""), "V", "times a plain number");
        assert_eq!(symbol(times, "", "Volt"), "V");
        assert_eq!(symbol(times, "", ""), "");
    }

    #[test]
    fn a_product_without_a_name_is_written_of_both() {
        assert_eq!(symbol(Operator::Product(OTHER), "Volt", "Volt"), "V²");
        assert_eq!(symbol(Operator::Product(OTHER), "rpm_of_mine", "Ampere"), "rpm_of_mine·A");
        assert_eq!(symbol(Operator::Ratio(OTHER), "rpm_of_mine", "Ampere"), "rpm_of_mine/A");
    }

    #[test]
    fn values_with_a_prefix_come_out_in_the_unit_itself() {
        let (symbol, gains) = of(Operator::Product(OTHER), "mV", "Ampere");
        assert_eq!(symbol, "W");
        assert!((gains.result - 0.001).abs() < 1e-12, "{gains:?}");
        let (symbol, gains) = of(Operator::Sum(OTHER), "Volt", "mV");
        assert_eq!((symbol.as_str(), gains.result), ("V", 1.0));
        assert!((gains.second - 0.001).abs() < 1e-12, "{gains:?}");
    }

    #[test]
    fn time_goes_into_the_unit() {
        let one = |operator, first: &str| {
            let made = made(operator, &unit(first), None).expect("of one track");
            made.unit.as_ref().map(unit_symbol).unwrap_or_default()
        };
        assert_eq!(one(Operator::Integral, "Ampere"), "C");
        assert_eq!(one(Operator::Integral, "Watt"), "J");
        assert_eq!(one(Operator::Integral, ""), "s");
        assert_eq!(one(Operator::Derivative, "Volt"), "V/s");
        assert_eq!(one(Operator::Derivative, ""), "/s", "no hertz");
        assert_eq!(one(Operator::Absolute, "Volt"), "V");
    }

    #[test]
    fn two_quantities_are_not_added() {
        let refused =
            |first: &str, second: &str| made(Operator::Sum(OTHER), &unit(first), Some(&unit(second))).expect_err("two quantities");
        let why = refused("Volt", "Ampere");
        assert!(why.contains("a voltage") && why.contains("a current"), "{why}");
        assert!(refused("Volt", "").contains("a plain number"));
        assert!(made(Operator::Difference(OTHER), &unit("Volt"), Some(&unit("Volt"))).is_ok());
        assert!(made(Operator::Sum(OTHER), &unit(""), Some(&unit(""))).is_ok());
    }
}
