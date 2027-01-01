//! The units a DBC file names in its own words.

use crate::Signal;
use ww_numeric::NumericValue;
use ww_si::units::{
    Acceleration, Ampere, AngularVelocity, Degree, FootInternational, Gram, Hertz, Hour, Jerk, Joule, Kelvin, Kilometre, Litre, Meter,
    MilePerHour, Minute, Newton, Ohm, Pascal, Per, Psi, Radian, Ratio, Second, Speed, Times, Torque, Turn, Volt, Watt, Weber,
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

/// How a temperature in degrees Celsius is shown, however the file writes it.
pub const CELSIUS: &str = "°C";

/// The unit that `text` of a file names; `None` for one that is not known, which stays text. A temperature in °C is a
/// place on a scale with another zero than its unit's, so it stays text too.
pub fn known_unit(text: &str) -> Option<KnownUnit> {
    let text = text.trim();
    let (_, prefix, unit) = NAMED.iter().find(|(names, ..)| names.contains(&text))?;
    Some(KnownUnit { prefix: *prefix, unit: unit() })
}

impl Signal {
    /// The unit of its value, as [known_unit] finds it; `None` where the degrees of a temperature are no angle.
    pub fn known_unit(&self) -> Option<KnownUnit> {
        if self.is_temperature() && DEGREES.contains(&self.unit.trim()) {
            None
        } else {
            known_unit(&self.unit)
        }
    }

    /// The unit of its value as text: [CELSIUS] for a temperature in degrees Celsius, else as the file writes it. A `C` may be
    /// a coulomb, so it is a temperature only where the signal's name or comment says so.
    pub fn unit_text(&self) -> &str {
        let unit = self.unit.trim();
        if CELSIUS_NAMES.contains(&unit) || (unit == "C" && self.is_temperature()) {
            CELSIUS
        } else {
            &self.unit
        }
    }

    /// Whether its name or its comment says that it is a temperature.
    fn is_temperature(&self) -> bool {
        // `BatTempTarget` is one, `Attempts` is none
        const OTHER_WORDS: [&str; 7] = ["attempt", "Attempt", "ATTEMPT", "emplate", "emporar", "TEMPORARY", "TEMPORARILY"];
        let is_named = self.name.to_ascii_lowercase().contains("temp") && !OTHER_WORDS.iter().any(|word| self.name.contains(word));
        is_named || self.comment.to_ascii_lowercase().contains("temperature")
    }
}

/// The names files give the degree of an angle, which some give a temperature too.
const DEGREES: &[&str] = &["deg", "Deg", "degs", "degree", "Degree", "degrees", "Degrees", "°"];

/// The names files give the degree Celsius, but for `C`.
const CELSIUS_NAMES: &[&str] = &[
    "°C",
    "℃",
    "degC",
    "DegC",
    "deg C",
    "degreeC",
    "degreesC",
    "Degrees C",
    "degrees C",
    "Unit_DegreCelsi",
];

ww_si::unit! {
    /// The bar, 100 kPa: no unit of the SI, and what most files give a pressure in.
    pub struct Bar = "bar" (long "bar"), [kg 1, m -1, s -2], Pow10(5);
}

/// The names files give a unit, its prefix and what makes the unit.
type Named = (&'static [&'static str], Prefix, fn() -> SIExpr<'static>);

/// The units by the names files give them. Names like `Unit_Secon` come from a program that cuts words. Left out is what may be
/// two things: `g` is a gram or the fall of a body, `NM` a torque or a nautical mile.
const NAMED: &[Named] = &[
    (&["V", "Volt", "volt", "Volts", "volts", "VOLT", "Unit_Volt"], Prefix::Unit, SIExpr::of::<Volt>),
    (&["mV"], Prefix::Milli, SIExpr::of::<Volt>),
    (&["A", "Amps", "ampere", "Unit_Amper"], Prefix::Unit, SIExpr::of::<Ampere>),
    (&["mA", "Unit_MilliAmper"], Prefix::Milli, SIExpr::of::<Ampere>),
    (&["W", "watts", "Unit_Watt"], Prefix::Unit, SIExpr::of::<Watt>),
    (&["kW", "KW", "kw", "Unit_KiloWatt"], Prefix::Kilo, SIExpr::of::<Watt>),
    (&["Ohm", "ohm", "Ω", "Unit_Ohm"], Prefix::Unit, SIExpr::of::<Ohm>),
    (&["mOhm", "milliohm"], Prefix::Milli, SIExpr::of::<Ohm>),
    (&["kOhm"], Prefix::Kilo, SIExpr::of::<Ohm>),
    (&["Wb"], Prefix::Unit, SIExpr::of::<Weber>),
    (
        &["Ah", "AmpHour", "amperehour", "ampere*hour", "Unit_AmperHour"],
        Prefix::Unit,
        SIExpr::of::<Times<Ampere, Hour>>,
    ),
    (&["Wh", "watt*hour", "Unit_WattHour"], Prefix::Unit, SIExpr::of::<Times<Watt, Hour>>),
    (&["kWh", "KWh"], Prefix::Kilo, SIExpr::of::<Times<Watt, Hour>>),
    (
        &["rpm", "RPM", "1/min", "U/min", "r/min", "R/min", "rev/min", "Unit_MinutInver"],
        Prefix::Unit,
        SIExpr::of::<Per<Turn, Minute>>,
    ),
    (
        &[
            "km/h",
            "kph",
            "kmh",
            "km/hr",
            "Km/h",
            "KPH",
            "Kph",
            "km / h",
            "kilometer/hour",
            "Unit_KiloMeterPerHour",
            "Unit_KilometerPerHour",
        ],
        Prefix::Unit,
        SIExpr::of::<Per<Kilometre, Hour>>,
    ),
    (&["mph", "MPH"], Prefix::Unit, SIExpr::of::<MilePerHour>),
    (&["m/s", "m/sec", "meters/sec", "Unit_MeterPerSecond"], Prefix::Unit, SIExpr::of::<Speed>),
    (
        &[
            "m/s^2",
            "m/s2",
            "m/s²",
            "m/sec^2",
            "meters/sec/sec",
            "Unit_MeterPerSeconSquar",
            "Unit_MeterPerSquareSecond",
        ],
        Prefix::Unit,
        SIExpr::of::<Acceleration>,
    ),
    (&["m/s^3", "m/s3", "m/s³", "Unit_MeterPerCubicSecon"], Prefix::Unit, SIExpr::of::<Jerk>),
    (&["km", "Km", "KM", "kilometer", "Unit_KiloMeter"], Prefix::Kilo, SIExpr::of::<Meter>),
    (&["m", "meter", "meters", "Meters", "Unit_Meter"], Prefix::Unit, SIExpr::of::<Meter>),
    (&["cm", "Unit_Centimeter"], Prefix::Centi, SIExpr::of::<Meter>),
    (&["mm", "millimeter", "Unit_MilliMeter"], Prefix::Milli, SIExpr::of::<Meter>),
    (&["feet"], Prefix::Unit, SIExpr::of::<FootInternational>),
    (&["1/m", "1/meter"], Prefix::Unit, SIExpr::of::<Per<Ratio, Meter>>),
    (&["kg", "kilogram", "Unit_KiloGram"], Prefix::Kilo, SIExpr::of::<Gram>),
    (&["g/s", "grams/sec"], Prefix::Unit, SIExpr::of::<Per<Gram, Second>>),
    (&["N"], Prefix::Unit, SIExpr::of::<Newton>),
    (&["kN", "Unit_KiloNewto"], Prefix::Kilo, SIExpr::of::<Newton>),
    (&["Nm", "N·m", "N*m", "N.m", "Unit_NewtoMeter"], Prefix::Unit, SIExpr::of::<Torque>),
    (&["cNm", "Unit_centiNewtoMeter"], Prefix::Centi, SIExpr::of::<Torque>),
    (&["Pa"], Prefix::Unit, SIExpr::of::<Pascal>),
    (&["hPa", "mbar", "Millibar", "Unit_MilliBar"], Prefix::Hecto, SIExpr::of::<Pascal>),
    (&["kPa", "KPa", "kilopascal", "KiloPascal"], Prefix::Kilo, SIExpr::of::<Pascal>),
    (&["MPa"], Prefix::Mega, SIExpr::of::<Pascal>),
    (&["bar", "Bar", "Unit_Bar"], Prefix::Unit, SIExpr::of::<Bar>),
    (&["psi", "Psi", "PSI"], Prefix::Unit, SIExpr::of::<Psi>),
    (&["J"], Prefix::Unit, SIExpr::of::<Joule>),
    (&["kJ"], Prefix::Kilo, SIExpr::of::<Joule>),
    (&["MJ"], Prefix::Mega, SIExpr::of::<Joule>),
    (&["l", "L", "liter", "liters", "litre", "Unit_Liter"], Prefix::Unit, SIExpr::of::<Litre>),
    (&["ml", "Unit_MilliLiter"], Prefix::Milli, SIExpr::of::<Litre>),
    (&["l/h", "L/h", "liters/hr"], Prefix::Unit, SIExpr::of::<Per<Litre, Hour>>),
    (&["l/min", "L/min"], Prefix::Unit, SIExpr::of::<Per<Litre, Minute>>),
    (&["l/s", "liter/second"], Prefix::Unit, SIExpr::of::<Per<Litre, Second>>),
    (&["%", "percent", "Percent", "Unit_PerCent", "Unit_Percent"], Prefix::Centi, SIExpr::of::<Ratio>),
    (&["1", "unitless", "Unitless", "ratio", "Unit_None"], Prefix::Unit, SIExpr::of::<Ratio>),
    (&["Hz", "Unit_Hertz"], Prefix::Unit, SIExpr::of::<Hertz>),
    (&["kHz"], Prefix::Kilo, SIExpr::of::<Hertz>),
    (&["MHz"], Prefix::Mega, SIExpr::of::<Hertz>),
    (
        &["s", "sec", "secs", "second", "seconds", "Seconds", "Unit_Secon"],
        Prefix::Unit,
        SIExpr::of::<Second>,
    ),
    (&["ms", "millisecond", "Unit_MilliSecon"], Prefix::Milli, SIExpr::of::<Second>),
    (&["us", "µs", "usec", "uSec"], Prefix::Micro, SIExpr::of::<Second>),
    (&["min", "minute", "minutes", "Minute", "Minutes", "Unit_Minut"], Prefix::Unit, SIExpr::of::<Minute>),
    (&["h", "hr", "hour", "hours", "Hour", "Hours", "Unit_Hours"], Prefix::Unit, SIExpr::of::<Hour>),
    (&["K"], Prefix::Unit, SIExpr::of::<Kelvin>),
    (
        &[
            "deg",
            "Deg",
            "degs",
            "degree",
            "Degree",
            "degrees",
            "Degrees",
            "°",
            "Unit_DegreOfArc",
        ],
        Prefix::Unit,
        SIExpr::of::<Degree>,
    ),
    (
        &[
            "deg/s",
            "°/s",
            "deg/sec",
            "degree/s",
            "degrees/s",
            "degrees/sec",
            "degrees/second",
            "Unit_DegreOfArcPerSecon",
            "Unit_DegreePerSecond",
        ],
        Prefix::Unit,
        SIExpr::of::<Per<Degree, Second>>,
    ),
    (&["deg/s^2", "deg/s2", "°/s²"], Prefix::Unit, SIExpr::of::<Per<Per<Degree, Second>, Second>>),
    (&["rad", "radians"], Prefix::Unit, SIExpr::of::<Radian>),
    (&["mrad"], Prefix::Milli, SIExpr::of::<Radian>),
    (&["rev", "turn", "turns", "revolution", "revolutions"], Prefix::Unit, SIExpr::of::<Turn>),
    (&["rev/s", "turn/s", "turns/s"], Prefix::Unit, SIExpr::of::<Per<Turn, Second>>),
    (
        &["rad/s", "radians/s", "radians/sec", "radians/second"],
        Prefix::Unit,
        SIExpr::of::<AngularVelocity>,
    ),
];
