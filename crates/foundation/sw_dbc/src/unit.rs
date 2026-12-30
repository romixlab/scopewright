//! The units a DBC file names in its own words.

use ww_numeric::NumericValue;
use ww_si::units::{
    Ampere, Degree, Gram, Hertz, Hour, Joule, Kilometre, Litre, Meter, Minute, Newton, Ohm, Pascal, Per, Radian, Ratio, Second, Speed,
    Times, Torque, Turn, Volt, Watt,
};
use ww_si::{AnyQuantity, Prefix, SIExpr};

/// A unit a text names, with its prefix: `mV` is milli and volt.
#[derive(Debug, Clone, PartialEq)]
pub struct KnownUnit {
    /// The prefix.
    pub prefix: Prefix,
    /// The unit.
    pub unit: SIExpr<'static>,
}

impl KnownUnit {
    /// `value` of this unit.
    pub fn of(&self, value: f64) -> AnyQuantity<'static> {
        AnyQuantity {
            prefix: self.prefix,
            value: NumericValue::F64(value),
            unit: self.unit.clone(),
        }
    }
}

/// The unit that `text` of a file names; `None` for one that is not known, which stays text. A temperature in °C is a
/// place on a scale with another zero than its unit's, so it stays text too.
pub fn known_unit(text: &str) -> Option<KnownUnit> {
    let text = text.trim();
    let (_, prefix, unit) = NAMED.iter().find(|(name, ..)| *name == text)?;
    Some(KnownUnit { prefix: *prefix, unit: unit() })
}

/// A name files give a unit, its prefix and what makes the unit.
type Named = (&'static str, Prefix, fn() -> SIExpr<'static>);

/// The units by the names files give them.
const NAMED: [Named; 56] = [
    ("V", Prefix::Unit, SIExpr::of::<Volt>),
    ("mV", Prefix::Milli, SIExpr::of::<Volt>),
    ("A", Prefix::Unit, SIExpr::of::<Ampere>),
    ("mA", Prefix::Milli, SIExpr::of::<Ampere>),
    ("W", Prefix::Unit, SIExpr::of::<Watt>),
    ("kW", Prefix::Kilo, SIExpr::of::<Watt>),
    ("Ohm", Prefix::Unit, SIExpr::of::<Ohm>),
    ("ohm", Prefix::Unit, SIExpr::of::<Ohm>),
    ("Ω", Prefix::Unit, SIExpr::of::<Ohm>),
    ("Ah", Prefix::Unit, SIExpr::of::<Times<Ampere, Hour>>),
    ("Wh", Prefix::Unit, SIExpr::of::<Times<Watt, Hour>>),
    ("kWh", Prefix::Kilo, SIExpr::of::<Times<Watt, Hour>>),
    ("rpm", Prefix::Unit, SIExpr::of::<Per<Turn, Minute>>),
    ("RPM", Prefix::Unit, SIExpr::of::<Per<Turn, Minute>>),
    ("1/min", Prefix::Unit, SIExpr::of::<Per<Turn, Minute>>),
    ("U/min", Prefix::Unit, SIExpr::of::<Per<Turn, Minute>>),
    ("r/min", Prefix::Unit, SIExpr::of::<Per<Turn, Minute>>),
    ("km/h", Prefix::Unit, SIExpr::of::<Per<Kilometre, Hour>>),
    ("kph", Prefix::Unit, SIExpr::of::<Per<Kilometre, Hour>>),
    ("kmh", Prefix::Unit, SIExpr::of::<Per<Kilometre, Hour>>),
    ("km/hr", Prefix::Unit, SIExpr::of::<Per<Kilometre, Hour>>),
    ("m/s", Prefix::Unit, SIExpr::of::<Speed>),
    ("km", Prefix::Kilo, SIExpr::of::<Meter>),
    ("m", Prefix::Unit, SIExpr::of::<Meter>),
    ("mm", Prefix::Milli, SIExpr::of::<Meter>),
    ("kg", Prefix::Kilo, SIExpr::of::<Gram>),
    ("N", Prefix::Unit, SIExpr::of::<Newton>),
    ("Nm", Prefix::Unit, SIExpr::of::<Torque>),
    ("N·m", Prefix::Unit, SIExpr::of::<Torque>),
    ("N*m", Prefix::Unit, SIExpr::of::<Torque>),
    ("N.m", Prefix::Unit, SIExpr::of::<Torque>),
    ("Pa", Prefix::Unit, SIExpr::of::<Pascal>),
    ("kPa", Prefix::Kilo, SIExpr::of::<Pascal>),
    ("MPa", Prefix::Mega, SIExpr::of::<Pascal>),
    ("J", Prefix::Unit, SIExpr::of::<Joule>),
    ("kJ", Prefix::Kilo, SIExpr::of::<Joule>),
    ("l", Prefix::Unit, SIExpr::of::<Litre>),
    ("L", Prefix::Unit, SIExpr::of::<Litre>),
    ("l/h", Prefix::Unit, SIExpr::of::<Per<Litre, Hour>>),
    ("L/h", Prefix::Unit, SIExpr::of::<Per<Litre, Hour>>),
    ("%", Prefix::Centi, SIExpr::of::<Ratio>),
    ("Hz", Prefix::Unit, SIExpr::of::<Hertz>),
    ("kHz", Prefix::Kilo, SIExpr::of::<Hertz>),
    ("MHz", Prefix::Mega, SIExpr::of::<Hertz>),
    ("s", Prefix::Unit, SIExpr::of::<Second>),
    ("sec", Prefix::Unit, SIExpr::of::<Second>),
    ("ms", Prefix::Milli, SIExpr::of::<Second>),
    ("us", Prefix::Micro, SIExpr::of::<Second>),
    ("µs", Prefix::Micro, SIExpr::of::<Second>),
    ("min", Prefix::Unit, SIExpr::of::<Minute>),
    ("h", Prefix::Unit, SIExpr::of::<Hour>),
    ("deg", Prefix::Unit, SIExpr::of::<Degree>),
    ("°", Prefix::Unit, SIExpr::of::<Degree>),
    ("deg/s", Prefix::Unit, SIExpr::of::<Per<Degree, Second>>),
    ("°/s", Prefix::Unit, SIExpr::of::<Per<Degree, Second>>),
    ("rad", Prefix::Unit, SIExpr::of::<Radian>),
];
