//! The quantities a panel sends: whole numbers with a prefix, the only ones the dongle reads.
//!
//! The firmware decodes `u16`, `u32` and `i32`. A quantity made of a float, `Volt::base(1.8_f32)`, it refuses whole:
//! `PropertyDesFailed` for a write, `ArgsDesFailed` for a call. What a bar or a text gives as `f64` goes through here,
//! and so does a quantity read from a device before it is sent back.
//!
//! Each function rounds to the nearest whole number. A value that is not a number, infinite or too large for the dongle
//! is a [NotSendable]: the panel shows it at the control and sends nothing.

use core::fmt;
use ww_si::{Ampere, Micros, Millis, Second, Volt, Watt};

/// The ends of the numbers the dongle reads as `i32` and as `u32`.
const SIGNED: (f64, f64) = (i32::MIN as f64, i32::MAX as f64);
const UNSIGNED: (f64, f64) = (0.0, u32::MAX as f64);

/// A number and its unit: what it is called, and how many of the unit it is sent in make one.
#[derive(Debug, Clone, Copy)]
struct Scale {
    what: &'static str,
    unit: &'static str,
    per_unit: f64,
}

const VOLTS: Scale = Scale { what: "voltage", unit: "V", per_unit: 1e3 };
const AMPERES: Scale = Scale { what: "current", unit: "A", per_unit: 1e3 };
const WATTS: Scale = Scale { what: "power", unit: "W", per_unit: 1e3 };
const SECONDS: Scale = Scale { what: "time", unit: "s", per_unit: 1e3 };
const SHORT: Scale = Scale { per_unit: 1e6, ..SECONDS };

/// Why a value cannot be sent to the dongle. `what` names it: "voltage".
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NotSendable {
    /// It is not a number.
    NotANumber {
        /// What it is a value of.
        what: &'static str,
    },
    /// It has no end.
    Infinite {
        /// What it is a value of.
        what: &'static str,
    },
    /// The dongle's numbers do not reach it.
    OutOfRange {
        /// What it is a value of.
        what: &'static str,
        /// The value.
        value: f64,
        /// The least and the most that can be sent.
        range: (f64, f64),
        /// The unit of the three.
        unit: &'static str,
    },
}

impl fmt::Display for NotSendable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotANumber { what } => write!(f, "Not sent: the {what} is not a number"),
            Self::Infinite { what } => write!(f, "Not sent: the {what} is infinite"),
            Self::OutOfRange { what, value, range: (least, most), unit } => {
                write!(f, "Not sent: the {what} is {value} {unit}, the dongle reads {least} to {most} {unit}")
            }
        }
    }
}

impl core::error::Error for NotSendable {}

/// `volts` in whole millivolts.
pub fn volts(volts: f64) -> Result<Volt, NotSendable> {
    signed(volts, VOLTS).map(Volt::milli)
}

/// `amperes` in whole milliamperes.
pub fn amps(amperes: f64) -> Result<Ampere, NotSendable> {
    signed(amperes, AMPERES).map(Ampere::milli)
}

/// `watts` in whole milliwatts.
pub fn watts(watts: f64) -> Result<Watt, NotSendable> {
    signed(watts, WATTS).map(Watt::milli)
}

/// `seconds` in whole milliseconds, or in whole microseconds where milliseconds would lose a part of it. Microseconds
/// go up to 35 minutes.
pub fn secs(seconds: f64) -> Result<Second, NotSendable> {
    let micros = (seconds * SHORT.per_unit).round();
    let is_whole_millis = micros % 1e3 == 0.0;
    match signed(seconds, SHORT) {
        Ok(micros) if !is_whole_millis => Ok(Second::micro(micros)),
        _ => signed(seconds, SECONDS).map(Second::milli),
    }
}

/// `seconds` as a time in whole milliseconds.
pub fn millis(seconds: f64) -> Result<Millis<u32>, NotSendable> {
    unsigned(seconds, SECONDS).map(Millis::new)
}

/// `seconds` as a time in whole microseconds.
pub fn micros(seconds: f64) -> Result<Micros<u32>, NotSendable> {
    unsigned(seconds, SHORT).map(Micros::new)
}

/// `value` in the unit it is sent in, as an `i32`.
fn signed(value: f64, scale: Scale) -> Result<i32, NotSendable> {
    whole(value, scale, SIGNED).map(|whole| whole as i32)
}

/// As [signed], as a `u32`.
fn unsigned(value: f64, scale: Scale) -> Result<u32, NotSendable> {
    whole(value, scale, UNSIGNED).map(|whole| whole as u32)
}

/// The whole number nearest to `value` in the unit it is sent in, when it is within `range`.
fn whole(value: f64, Scale { what, unit, per_unit }: Scale, (least, most): (f64, f64)) -> Result<f64, NotSendable> {
    if value.is_nan() {
        return Err(NotSendable::NotANumber { what });
    }
    if value.is_infinite() {
        return Err(NotSendable::Infinite { what });
    }
    let whole = (value * per_unit).round();
    if (least..=most).contains(&whole) {
        Ok(whole)
    } else {
        let range = (least / per_unit, most / per_unit);
        Err(NotSendable::OutOfRange { what, value, range, unit })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use portwright_api::MeterDeadband;
    use wire_weaver::prelude::{DeserializeShrinkWrapOwned as _, SerializeShrinkWrapOwned as _};
    use ww_si::{Overflow, Prefix, Rounding};

    /// Whether the `$read` quantity is an `i32`, one of the types the firmware decodes.
    macro_rules! is_read {
        ($read:expr) => {
            $read.value.ty() == Volt::milli(0_i32).value.ty()
        };
    }

    #[test]
    fn a_quantity_arrives_as_a_whole_number_with_a_prefix() {
        let sent = MeterDeadband {
            voltage: volts(0.02).expect("it fits"),
            current: amps(-0.0104).expect("it fits"),
        };
        let bytes = sent.to_ww_bytes_owned().expect("it encodes");
        let read = MeterDeadband::from_ww_bytes_owned(&bytes).expect("it decodes");
        assert!(is_read!(read.voltage) && is_read!(read.current), "{read:?}");
        assert_eq!((read.voltage, read.current), (Volt::milli(20), Ampere::milli(-10)));

        let bytes = watts(2.5).expect("it fits").to_ww_bytes_owned().expect("it encodes");
        let read = Watt::from_ww_bytes_owned(&bytes).expect("it decodes");
        assert!(is_read!(read), "{read:?}");
        assert_eq!(read, Watt::milli(2_500));

        for (seconds, micros) in [(0.01, 10_000), (0.000_7, 700), (0.014_9, 14_900), (5.0, 5_000_000)] {
            let bytes = secs(seconds).expect("it fits").to_ww_bytes_owned().expect("it encodes");
            let read = Second::from_ww_bytes_owned(&bytes).expect("it decodes");
            assert!(is_read!(read), "{read:?}");
            assert_eq!(read.to_in::<i32>(Prefix::Micro, Rounding::NearestEven, Overflow::Checked), Some(micros));
        }
    }

    #[test]
    fn a_time_takes_the_largest_prefix_that_keeps_it_whole() {
        let prefix = |seconds| secs(seconds).expect("it fits").prefix;
        assert_eq!(prefix(0.25), Prefix::Milli);
        assert_eq!(prefix(0.000_7), Prefix::Micro);
        assert_eq!(prefix(7_200.000_5), Prefix::Milli, "too long for microseconds");
    }

    #[test]
    fn what_the_dongle_cannot_read_is_refused_with_the_reason() {
        let said = |refused: Option<NotSendable>| refused.expect("it is refused").to_string();
        assert_eq!(said(watts(f64::NAN).err()), "Not sent: the power is not a number");
        assert_eq!(said(secs(f64::NAN).err()), "Not sent: the time is not a number");
        assert_eq!(said(amps(f64::NEG_INFINITY).err()), "Not sent: the current is infinite");
        assert_eq!(said(secs(f64::INFINITY).err()), "Not sent: the time is infinite");
        assert_eq!(
            said(volts(3e6).err()),
            "Not sent: the voltage is 3000000 V, the dongle reads -2147483.648 to 2147483.647 V"
        );
        assert_eq!(said(micros(-1.0).err()), "Not sent: the time is -1 s, the dongle reads 0 to 4294.967295 s");
        assert!(millis(f64::NAN).is_err() && micros(5e3).is_err());
    }

    #[test]
    fn the_ends_of_the_range_are_sent() {
        assert_eq!(volts(2_147_483.647), Ok(Volt::milli(i32::MAX)));
        assert_eq!(volts(-2_147_483.648), Ok(Volt::milli(i32::MIN)));
        assert_eq!((millis(0.0), micros(1e-5)), (Ok(Millis::new(0)), Ok(Micros::new(10))));
    }
}
