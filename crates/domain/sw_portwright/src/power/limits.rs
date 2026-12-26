//! The limits a VBUS switch is guarded by, and the mode that says them.

use crate::send::{self, NotSendable};
use portwright_api::VbusMode;
use ww_si::{Ampere, Millis, Volt, Watt};

/// What a dragged voltage limit can be: the least, the most and its step, in volts.
const VOLTAGE: (f64, f64, f64) = (4.0, 21.0, 0.1);
/// As [VOLTAGE], in amperes.
const CURRENT: (f64, f64, f64) = (0.02, 3.3, 0.01);
/// As [VOLTAGE], in watts.
const POWER: (f64, f64, f64) = (0.1, 69.3, 0.1);
/// The power that follows the current limit: to the milliwatt, so that it never cuts before the current does.
const FOLLOWING: (f64, f64, f64) = (0.001, 69.3, 0.001);

/// Above what a VBUS switch cuts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Limits {
    /// The highest VBUS.
    pub voltage: Volt,
    /// The highest current; `None` while it is not guarded.
    pub current: Option<Ampere>,
    /// The highest power; `None` while it is not guarded.
    pub power: Option<Watt>,
    /// How long after each switch-on the current and the power are not judged; no control here changes it.
    pub trip_delay: Millis<u32>,
}

impl Default for Limits {
    /// Plain USB: 5.5 V and nothing else.
    fn default() -> Self {
        Self {
            voltage: Volt::milli(5_500),
            current: None,
            power: None,
            trip_delay: Millis::new(0),
        }
    }
}

impl Limits {
    /// The limits `mode` says; `None` for one that says none, as `ForceOff`.
    pub fn of(mode: &VbusMode) -> Option<Self> {
        match mode {
            VbusMode::ForceOn { max_voltage } => Some(Self { voltage: *max_voltage, ..Self::default() }),
            VbusMode::Auto { max_voltage, max_current, max_power, trip_delay } => Some(Self {
                voltage: *max_voltage,
                current: Some(*max_current),
                power: Some(*max_power),
                trip_delay: *trip_delay,
            }),
            _ => None,
        }
    }

    /// The mode that switches on with these limits.
    pub fn mode(&self) -> Result<VbusMode, NotSendable> {
        let max_voltage = send::volts(self.voltage)?;
        if self.current.is_none() && self.power.is_none() {
            return Ok(VbusMode::ForceOn { max_voltage });
        }
        // the dongle takes current and power together only: one that is not set is the most it takes
        let max_current = self.current.map_or(CURRENT.1, |current| current.to_f64());
        let max_power = match self.power {
            Some(power) => power.to_f64(),
            None => within(self.voltage.to_f64() * max_current, FOLLOWING),
        };
        Ok(VbusMode::Auto {
            max_voltage,
            max_current: send::amps(Ampere::base(max_current))?,
            max_power: send::watts(Watt::base(max_power))?,
            trip_delay: self.trip_delay,
        })
    }

    /// These limits with the voltage `wanted`. A power limit that follows the current limit goes on following it.
    pub fn with_voltage(self, wanted: Volt) -> Result<Self, NotSendable> {
        let voltage = send::volts(Volt::base(within(wanted.to_f64(), VOLTAGE)))?;
        let power = match self.current {
            Some(current) if self.is_following() => Some(product(voltage, current)?),
            _ => self.power,
        };
        Ok(Self { voltage, power, ..self })
    }

    /// These limits with the current `wanted`, and the power that goes with it unless it was set by itself.
    pub fn with_current(self, wanted: Ampere) -> Result<Self, NotSendable> {
        let current = send::amps(Ampere::base(within(wanted.to_f64(), CURRENT)))?;
        let follows = self.power.is_none() || self.is_following();
        let power = if follows {
            Some(product(self.voltage, current)?)
        } else {
            self.power
        };
        Ok(Self { current: Some(current), power, ..self })
    }

    /// These limits with the power `wanted`. The dongle guards power only together with the current, so that one is
    /// set too: the most it takes.
    pub fn with_power(self, wanted: Watt) -> Result<Self, NotSendable> {
        let power = send::watts(Watt::base(within(wanted.to_f64(), POWER)))?;
        let current = match self.current {
            Some(current) => current,
            None => send::amps(Ampere::base(CURRENT.1))?,
        };
        Ok(Self { current: Some(current), power: Some(power), ..self })
    }

    /// Whether the power limit is the voltage limit times the current limit.
    fn is_following(&self) -> bool {
        let (Some(current), Some(power)) = (self.current, self.power) else {
            return false;
        };
        product(self.voltage, current).is_ok_and(|both| (both.to_f64() - power.to_f64()).abs() < FOLLOWING.2 / 2.0)
    }
}

/// `voltage` times `current`.
fn product(voltage: Volt, current: Ampere) -> Result<Watt, NotSendable> {
    send::watts(Watt::base(within(voltage.to_f64() * current.to_f64(), FOLLOWING)))
}

/// `value` on the steps of its range.
fn within(value: f64, (least, most, step): (f64, f64, f64)) -> f64 {
    ((value / step).round() * step).clamp(least, most)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guarded() -> Limits {
        Limits::default().with_current(Ampere::milli(2_000)).expect("it fits")
    }

    #[test]
    fn a_voltage_alone_only_forces_the_switch_on() {
        assert_eq!(Limits::default().mode().expect("it fits"), VbusMode::ForceOn { max_voltage: Volt::milli(5_500) });
        assert_eq!(Limits::of(&VbusMode::ForceOff), None);
    }

    #[test]
    fn a_mode_says_the_limits_it_was_made_of() {
        assert_eq!(Limits::of(&guarded().mode().expect("it fits")), Some(guarded()));
        assert_eq!(Limits::of(&Limits::default().mode().expect("it fits")), Some(Limits::default()));
    }

    #[test]
    fn a_dragged_limit_keeps_the_trip_delay() {
        let delayed = Limits { trip_delay: Millis::new(50), ..guarded() };
        assert_eq!(Limits::of(&delayed.mode().expect("it fits")), Some(delayed));
        let dragged = [
            delayed.with_voltage(Volt::milli(9_000)),
            delayed.with_current(Ampere::milli(1_000)),
            delayed.with_power(Watt::milli(5_000)),
        ];
        for limits in dragged {
            assert_eq!(limits.expect("it fits").trip_delay, Millis::new(50));
        }
    }

    #[test]
    fn the_power_follows_the_current_until_it_is_set() {
        assert_eq!(guarded().power, Some(Watt::milli(11_000)));
        assert_eq!(guarded().with_voltage(Volt::milli(9_000)).expect("it fits").power, Some(Watt::milli(18_000)));
        let set = guarded().with_power(Watt::milli(5_000)).expect("it fits");
        assert_eq!(set.with_current(Ampere::milli(1_000)).expect("it fits").power, Some(Watt::milli(5_000)));
        assert_eq!(set.with_voltage(Volt::milli(9_000)).expect("it fits").power, Some(Watt::milli(5_000)));
    }

    #[test]
    fn a_power_limit_alone_takes_the_most_current() {
        let limits = Limits::default().with_power(Watt::milli(5_000)).expect("it fits");
        assert_eq!(limits.current, Some(Ampere::milli(3_300)));
    }

    #[test]
    fn a_limit_that_is_no_number_makes_no_mode() {
        let broken = Limits { voltage: Volt::base(f32::NAN), ..Limits::default() };
        assert_eq!(broken.mode(), Err(NotSendable::NotANumber { what: "voltage" }));
        assert!(Limits::default().with_current(Ampere::base(f32::NAN)).is_err());
        assert!(broken.with_current(Ampere::milli(500)).is_err(), "its power follows from the voltage");
    }

    #[test]
    fn a_limit_stays_in_its_range_and_on_its_steps() {
        let volts = |millis: i32| Limits::default().with_voltage(Volt::milli(millis)).expect("it fits").voltage;
        assert_eq!(volts(1_000), Volt::milli(4_000));
        assert_eq!(volts(30_000), Volt::milli(21_000));
        assert_eq!(volts(5_633), Volt::milli(5_600));
    }
}
