//! The units a DBC file names in its own words.

use ww_numeric::NumericValue;
use ww_si::units::{
    Ampere, Degree, Gram, Hertz, Hour, Joule, Kilometre, Litre, Meter, Minute, Newton, Ohm, Pascal, Per, Radian, Ratio, Second, Speed,
    Times, Torque, Turn, Volt, Watt,
};
use ww_si::{AnyQuantity, Prefix, SIExpr, Unit};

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
    electrical(text).or_else(|| mechanical(text)).or_else(|| others(text))
}

/// `U` with `prefix`.
fn unit<U: Unit>(prefix: Prefix) -> Option<KnownUnit> {
    Some(KnownUnit { prefix, unit: SIExpr::of::<U>() })
}

fn electrical(text: &str) -> Option<KnownUnit> {
    match text {
        "V" => unit::<Volt>(Prefix::Unit),
        "mV" => unit::<Volt>(Prefix::Milli),
        "A" => unit::<Ampere>(Prefix::Unit),
        "mA" => unit::<Ampere>(Prefix::Milli),
        "W" => unit::<Watt>(Prefix::Unit),
        "kW" => unit::<Watt>(Prefix::Kilo),
        "Ohm" | "ohm" | "Ω" => unit::<Ohm>(Prefix::Unit),
        "Ah" => unit::<Times<Ampere, Hour>>(Prefix::Unit),
        "Wh" => unit::<Times<Watt, Hour>>(Prefix::Unit),
        "kWh" => unit::<Times<Watt, Hour>>(Prefix::Kilo),
        _ => None,
    }
}

fn mechanical(text: &str) -> Option<KnownUnit> {
    match text {
        "rpm" | "RPM" | "1/min" | "U/min" | "r/min" => unit::<Per<Turn, Minute>>(Prefix::Unit),
        "km/h" | "kph" | "kmh" | "km/hr" => unit::<Per<Kilometre, Hour>>(Prefix::Unit),
        "m/s" => unit::<Speed>(Prefix::Unit),
        "km" => unit::<Meter>(Prefix::Kilo),
        "m" => unit::<Meter>(Prefix::Unit),
        "mm" => unit::<Meter>(Prefix::Milli),
        "kg" => unit::<Gram>(Prefix::Kilo),
        "N" => unit::<Newton>(Prefix::Unit),
        "Nm" | "N·m" | "N*m" | "N.m" => unit::<Torque>(Prefix::Unit),
        "Pa" => unit::<Pascal>(Prefix::Unit),
        "kPa" => unit::<Pascal>(Prefix::Kilo),
        "MPa" => unit::<Pascal>(Prefix::Mega),
        "J" => unit::<Joule>(Prefix::Unit),
        "kJ" => unit::<Joule>(Prefix::Kilo),
        "l" | "L" => unit::<Litre>(Prefix::Unit),
        "l/h" | "L/h" => unit::<Per<Litre, Hour>>(Prefix::Unit),
        _ => None,
    }
}

fn others(text: &str) -> Option<KnownUnit> {
    match text {
        "%" => unit::<Ratio>(Prefix::Centi),
        "Hz" => unit::<Hertz>(Prefix::Unit),
        "kHz" => unit::<Hertz>(Prefix::Kilo),
        "MHz" => unit::<Hertz>(Prefix::Mega),
        "s" | "sec" => unit::<Second>(Prefix::Unit),
        "ms" => unit::<Second>(Prefix::Milli),
        "us" | "µs" => unit::<Second>(Prefix::Micro),
        "min" => unit::<Minute>(Prefix::Unit),
        "h" => unit::<Hour>(Prefix::Unit),
        "deg" | "°" => unit::<Degree>(Prefix::Unit),
        "deg/s" | "°/s" => unit::<Per<Degree, Second>>(Prefix::Unit),
        "rad" => unit::<Radian>(Prefix::Unit),
        _ => None,
    }
}
