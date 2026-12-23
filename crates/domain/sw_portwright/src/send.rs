//! The quantities a panel sends: whole numbers with a prefix, the only ones the dongle reads.
//!
//! The firmware decodes `u16`, `u32` and `i32`. A quantity made of a float, `Volt::base(1.8_f32)`, it refuses whole:
//! `PropertyDesFailed` for a write, `ArgsDesFailed` for a call. What a bar or a text gives as `f64` goes through here,
//! and so does a quantity read from a device before it is sent back.
//!
//! Each function rounds to the nearest whole number. A value that is not a number, infinite or too large for the dongle
//! is a [NotSendable]: the panel shows it at the control and sends nothing.

use core::fmt;
use ww_si::exact_units::Unit;
use ww_si::ww_numeric::NumericValue;
use ww_si::{Ampere, Micros, Millis, Overflow, Prefix, Quantity, Rounding, Second, ToIn, Volt, Watt};

/// What a quantity is called, and its unit.
type Named = (&'static str, &'static str);

const VOLTAGE: Named = ("voltage", "V");
const CURRENT: Named = ("current", "A");
const POWER: Named = ("power", "W");
const TIME: Named = ("time", "s");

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

/// `voltage` in whole millivolts.
pub fn volts(voltage: Volt) -> Result<Volt, NotSendable> {
    signed(voltage, Prefix::Milli, VOLTAGE).map(Volt::milli)
}

/// `current` in whole milliamperes.
pub fn amps(current: Ampere) -> Result<Ampere, NotSendable> {
    signed(current, Prefix::Milli, CURRENT).map(Ampere::milli)
}

/// `power` in whole milliwatts.
pub fn watts(power: Watt) -> Result<Watt, NotSendable> {
    signed(power, Prefix::Milli, POWER).map(Watt::milli)
}

/// `time` in whole milliseconds, or in whole microseconds where milliseconds would lose a part of it. Microseconds go
/// up to 35 minutes.
pub fn secs(time: Second) -> Result<Second, NotSendable> {
    let coarse = signed(time, Prefix::Milli, TIME).map(Second::milli)?;
    let fine = signed(time, Prefix::Micro, TIME).map(Second::micro);
    Ok(fine.ok().filter(|fine| *fine != coarse).unwrap_or(coarse))
}

/// `time` in whole milliseconds, as a plain time.
pub fn millis(time: Second) -> Result<Millis<u32>, NotSendable> {
    unsigned(time, Prefix::Milli, TIME).map(Millis::new)
}

/// `time` in whole microseconds, as a plain time.
pub fn micros(time: Second) -> Result<Micros<u32>, NotSendable> {
    unsigned(time, Prefix::Micro, TIME).map(Micros::new)
}

/// `quantity` in units of `prefix`, as an `i32`.
fn signed<U: Unit>(quantity: Quantity<U>, prefix: Prefix, named: Named) -> Result<i32, NotSendable> {
    whole(quantity, prefix, (i32::MIN, i32::MAX), named)
}

/// As [signed], as a `u32`.
fn unsigned<U: Unit>(quantity: Quantity<U>, prefix: Prefix, named: Named) -> Result<u32, NotSendable> {
    whole(quantity, prefix, (u32::MIN, u32::MAX), named)
}

/// The whole number of `prefix` nearest to `quantity`, when a `T`, which reaches from `least` to `most`, holds it.
fn whole<U: Unit, T: ToIn + Into<NumericValue>>(
    quantity: Quantity<U>,
    prefix: Prefix,
    (least, most): (T, T),
    (what, unit): Named,
) -> Result<T, NotSendable> {
    let value = quantity.to_f64();
    if value.is_nan() {
        return Err(NotSendable::NotANumber { what });
    }
    if value.is_infinite() {
        return Err(NotSendable::Infinite { what });
    }
    quantity.to_in(prefix, Rounding::NearestEven, Overflow::Checked).ok_or_else(|| {
        let range = (Quantity::<U>::new(prefix, least).to_f64(), Quantity::<U>::new(prefix, most).to_f64());
        NotSendable::OutOfRange { what, value, range, unit }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use portwright_api::MeterDeadband;
    use wire_weaver::prelude::{DeserializeShrinkWrapOwned as _, SerializeShrinkWrapOwned as _};

    /// Whether the `$read` quantity is an `i32`, one of the types the firmware decodes.
    macro_rules! is_read {
        ($read:expr) => {
            $read.value.ty() == Volt::milli(0_i32).value.ty()
        };
    }

    #[test]
    fn a_quantity_arrives_as_a_whole_number_with_a_prefix() {
        let sent = MeterDeadband {
            voltage: volts(Volt::base(0.02)).expect("it fits"),
            current: amps(Ampere::base(-0.0104)).expect("it fits"),
        };
        let bytes = sent.to_ww_bytes_owned().expect("it encodes");
        let read = MeterDeadband::from_ww_bytes_owned(&bytes).expect("it decodes");
        assert!(is_read!(read.voltage) && is_read!(read.current), "{read:?}");
        assert_eq!((read.voltage, read.current), (Volt::milli(20), Ampere::milli(-10)));

        let bytes = watts(Watt::base(2.5)).expect("it fits").to_ww_bytes_owned().expect("it encodes");
        let read = Watt::from_ww_bytes_owned(&bytes).expect("it decodes");
        assert!(is_read!(read), "{read:?}");
        assert_eq!(read, Watt::milli(2_500));

        for (seconds, micros) in [(0.01, 10_000), (0.000_7, 700), (0.014_9, 14_900), (5.0, 5_000_000)] {
            let bytes = secs(Second::base(seconds)).expect("it fits").to_ww_bytes_owned().expect("it encodes");
            let read = Second::from_ww_bytes_owned(&bytes).expect("it decodes");
            assert!(is_read!(read), "{read:?}");
            assert_eq!(read.to_in::<i32>(Prefix::Micro, Rounding::NearestEven, Overflow::Checked), Some(micros));
        }
    }

    #[test]
    fn a_time_takes_the_largest_prefix_that_keeps_it_whole() {
        let prefix = |seconds| secs(Second::base(seconds)).expect("it fits").prefix;
        assert_eq!(prefix(0.25), Prefix::Milli);
        assert_eq!(prefix(0.000_7), Prefix::Micro);
        assert_eq!(prefix(7_200.000_5), Prefix::Milli, "too long for microseconds");
    }

    #[test]
    fn what_the_dongle_cannot_read_is_refused_with_the_reason() {
        let said = |refused: Option<NotSendable>| refused.expect("it is refused").to_string();
        assert_eq!(said(watts(Watt::base(f64::NAN)).err()), "Not sent: the power is not a number");
        assert_eq!(said(secs(Second::base(f64::NAN)).err()), "Not sent: the time is not a number");
        assert_eq!(said(amps(Ampere::base(f64::NEG_INFINITY)).err()), "Not sent: the current is infinite");
        assert_eq!(said(secs(Second::base(f64::INFINITY)).err()), "Not sent: the time is infinite");
        assert_eq!(
            said(volts(Volt::base(3e6)).err()),
            "Not sent: the voltage is 3000000 V, the dongle reads -2147483.648 to 2147483.647 V"
        );
        assert_eq!(
            said(micros(Second::base(-1.0)).err()),
            "Not sent: the time is -1 s, the dongle reads 0 to 4294.967295 s"
        );
        assert!(millis(Second::base(f64::NAN)).is_err() && micros(Second::base(5e3)).is_err());
    }

    #[test]
    fn the_ends_of_the_range_are_sent() {
        assert_eq!(volts(Volt::base(2_147_483.647)), Ok(Volt::milli(i32::MAX)));
        assert_eq!(volts(Volt::base(-2_147_483.648)), Ok(Volt::milli(i32::MIN)));
        assert_eq!((millis(Second::base(0.0)), micros(Second::base(1e-5))), (Ok(Millis::new(0)), Ok(Micros::new(10))));
    }
}
