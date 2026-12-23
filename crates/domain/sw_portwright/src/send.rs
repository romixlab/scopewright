//! The quantities a panel sends: whole numbers with a prefix, the only ones the dongle reads.
//!
//! The firmware decodes `u16`, `u32` and `i32`. A quantity made of a float, `Volt::base(1.8_f32)`, it refuses whole:
//! `PropertyDesFailed` for a write, `ArgsDesFailed` for a call. What a bar or a text gives as `f64` goes through here,
//! and so does a quantity read from a device before it is sent back.
//!
//! Each function rounds to the nearest whole number and stops at the ends of `i32`. No control gives a value that is
//! not a number; one becomes 0, which is off for a level and which the dongle refuses as a limit or a time.

use ww_si::{Ampere, Second, Volt, Watt};

/// `volts` in whole millivolts.
pub fn volts(volts: f64) -> Volt {
    Volt::milli(whole(volts * 1e3))
}

/// `amperes` in whole milliamperes.
pub fn amps(amperes: f64) -> Ampere {
    Ampere::milli(whole(amperes * 1e3))
}

/// `watts` in whole milliwatts.
pub fn watts(watts: f64) -> Watt {
    Watt::milli(whole(watts * 1e3))
}

/// `seconds` in whole milliseconds, or in whole microseconds where milliseconds would lose a part of it. Microseconds
/// go up to 35 minutes.
pub fn secs(seconds: f64) -> Second {
    let micros = (seconds * 1e6).round();
    let is_whole_millis = micros % 1e3 == 0.0;
    if is_whole_millis || micros.abs() > f64::from(i32::MAX) {
        Second::milli(whole(seconds * 1e3))
    } else {
        Second::micro(whole(micros))
    }
}

/// The nearest `i32`; 0 for what is not a number.
fn whole(value: f64) -> i32 {
    value.round() as i32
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
        let sent = MeterDeadband { voltage: volts(0.02), current: amps(-0.0104) };
        let bytes = sent.to_ww_bytes_owned().expect("it encodes");
        let read = MeterDeadband::from_ww_bytes_owned(&bytes).expect("it decodes");
        assert!(is_read!(read.voltage) && is_read!(read.current), "{read:?}");
        assert_eq!((read.voltage, read.current), (Volt::milli(20), Ampere::milli(-10)));

        let bytes = watts(2.5).to_ww_bytes_owned().expect("it encodes");
        let read = Watt::from_ww_bytes_owned(&bytes).expect("it decodes");
        assert!(is_read!(read), "{read:?}");
        assert_eq!(read, Watt::milli(2_500));

        for (seconds, micros) in [(0.01, 10_000), (0.000_7, 700), (0.014_9, 14_900), (5.0, 5_000_000)] {
            let bytes = secs(seconds).to_ww_bytes_owned().expect("it encodes");
            let read = Second::from_ww_bytes_owned(&bytes).expect("it decodes");
            assert!(is_read!(read), "{read:?}");
            assert_eq!(read.to_in::<i32>(Prefix::Micro, Rounding::NearestEven, Overflow::Checked), Some(micros));
        }
    }

    #[test]
    fn a_time_takes_the_largest_prefix_that_keeps_it_whole() {
        assert_eq!(secs(0.25).prefix, Prefix::Milli);
        assert_eq!(secs(0.000_7).prefix, Prefix::Micro);
        assert_eq!(secs(7_200.000_5).prefix, Prefix::Milli, "too long for microseconds");
    }

    #[test]
    fn a_value_out_of_range_stops_at_its_end_and_no_number_is_zero() {
        assert_eq!(volts(1e12), Volt::milli(i32::MAX));
        assert_eq!(amps(f64::NEG_INFINITY), Ampere::milli(i32::MIN));
        assert_eq!(secs(f64::INFINITY), Second::milli(i32::MAX));
        assert_eq!(watts(f64::NAN), Watt::milli(0));
        assert_eq!(secs(f64::NAN), Second::milli(0));
    }
}
