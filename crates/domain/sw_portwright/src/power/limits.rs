//! The limits a VBUS switch is guarded by, and the mode that says them.

use portwright_api::VbusMode;
use ww_si::{Ampere, Prefix, Volt, Watt};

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
}

impl Default for Limits {
    /// Plain USB: 5.5 V and nothing else.
    fn default() -> Self {
        Self { voltage: Volt::milli(5_500), current: None, power: None }
    }
}

impl Limits {
    /// The limits `mode` says; `None` for one that says none, as `ForceOff`.
    pub fn of(mode: &VbusMode) -> Option<Self> {
        match mode {
            VbusMode::ForceOn { max_voltage } => Some(Self { voltage: *max_voltage, current: None, power: None }),
            VbusMode::Auto { max_voltage, max_current, max_power } => Some(Self {
                voltage: *max_voltage,
                current: Some(*max_current),
                power: Some(*max_power),
            }),
            _ => None,
        }
    }

    /// The mode that switches on with these limits.
    ///
    /// The numbers are whole thousandths: the firmware reads no floats.
    pub fn mode(&self) -> VbusMode {
        let max_voltage = Volt::milli(thousandths(self.voltage.to_f64()));
        if self.current.is_none() && self.power.is_none() {
            return VbusMode::ForceOn { max_voltage };
        }
        // the dongle takes current and power together only: one that is not set is the most it takes
        let max_current = self.current.map_or(CURRENT.1, |current| current.to_f64());
        let max_power = match self.power {
            Some(power) => thousandths(power.to_f64()),
            None => within(self.voltage.to_f64() * max_current, FOLLOWING),
        };
        VbusMode::Auto {
            max_voltage,
            max_current: Ampere::milli(thousandths(max_current)),
            max_power: Watt::new(Prefix::Milli, max_power),
        }
    }

    /// These limits with the voltage `wanted`. A power limit that follows the current limit goes on following it.
    #[must_use]
    pub fn with_voltage(self, wanted: Volt) -> Self {
        let voltage = Volt::milli(within(wanted.to_f64(), VOLTAGE));
        let power = match self.current {
            Some(current) if self.is_following() => Some(product(voltage, current)),
            _ => self.power,
        };
        Self { voltage, current: self.current, power }
    }

    /// These limits with the current `wanted`, and the power that goes with it unless it was set by itself.
    #[must_use]
    pub fn with_current(self, wanted: Ampere) -> Self {
        let current = Ampere::milli(within(wanted.to_f64(), CURRENT));
        let follows = self.power.is_none() || self.is_following();
        let power = if follows {
            Some(product(self.voltage, current))
        } else {
            self.power
        };
        Self { voltage: self.voltage, current: Some(current), power }
    }

    /// These limits with the power `wanted`. The dongle guards power only together with the current, so that one is
    /// set too: the most it takes.
    #[must_use]
    pub fn with_power(self, wanted: Watt) -> Self {
        let power = Watt::new(Prefix::Milli, within(wanted.to_f64(), POWER));
        let current = self.current.unwrap_or_else(|| Ampere::milli(thousandths(CURRENT.1)));
        Self {
            voltage: self.voltage,
            current: Some(current),
            power: Some(power),
        }
    }

    /// Whether the power limit is the voltage limit times the current limit.
    fn is_following(&self) -> bool {
        let (Some(current), Some(power)) = (self.current, self.power) else {
            return false;
        };
        (product(self.voltage, current).to_f64() - power.to_f64()).abs() < FOLLOWING.2 / 2.0
    }
}

/// `voltage` times `current`.
fn product(voltage: Volt, current: Ampere) -> Watt {
    Watt::new(Prefix::Milli, within(voltage.to_f64() * current.to_f64(), FOLLOWING))
}

/// `value` on the steps of its range, in thousandths.
fn within(value: f64, (least, most, step): (f64, f64, f64)) -> i32 {
    thousandths(((value / step).round() * step).clamp(least, most))
}

/// `value` in whole thousandths.
fn thousandths(value: f64) -> i32 {
    (value * 1_000.0).round() as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guarded() -> Limits {
        Limits::default().with_current(Ampere::milli(2_000))
    }

    #[test]
    fn a_voltage_alone_only_forces_the_switch_on() {
        assert_eq!(Limits::default().mode(), VbusMode::ForceOn { max_voltage: Volt::milli(5_500) });
        assert_eq!(Limits::of(&VbusMode::ForceOff), None);
    }

    #[test]
    fn a_mode_says_the_limits_it_was_made_of() {
        assert_eq!(Limits::of(&guarded().mode()), Some(guarded()));
        assert_eq!(Limits::of(&Limits::default().mode()), Some(Limits::default()));
    }

    #[test]
    fn the_power_follows_the_current_until_it_is_set() {
        let power = |limits: &Limits| limits.power.map(|power| thousandths(power.to_f64()));
        assert_eq!(power(&guarded()), Some(11_000));
        assert_eq!(power(&guarded().with_voltage(Volt::milli(9_000))), Some(18_000));
        let set = guarded().with_power(Watt::new(Prefix::Milli, 5_000));
        assert_eq!(power(&set.with_current(Ampere::milli(1_000))), Some(5_000));
        assert_eq!(power(&set.with_voltage(Volt::milli(9_000))), Some(5_000));
    }

    #[test]
    fn a_power_limit_alone_takes_the_most_current() {
        let limits = Limits::default().with_power(Watt::new(Prefix::Milli, 5_000));
        assert_eq!(limits.current, Some(Ampere::milli(3_300)));
    }

    #[test]
    fn a_limit_stays_in_its_range_and_on_its_steps() {
        let volts = |millis: i32| Limits::default().with_voltage(Volt::milli(millis)).voltage;
        assert_eq!(volts(1_000), Volt::milli(4_000));
        assert_eq!(volts(30_000), Volt::milli(21_000));
        assert_eq!(volts(5_633), Volt::milli(5_600));
    }
}
