//! The power switches: VBUS of the plug and of the header, the relay (PWR-1).

mod describe;
mod limits;
mod off_after;

use crate::meter::Meter;
use portwright_api::{DataPath, GuardTrip, PdSource, VbusMode, VbusState};
use sw_tree::live::{Model, Plan};
use sw_tree::typed::{Device, Value};
use wire_weaver::call::Error;
use wire_weaver::prelude::DeserializeShrinkWrapOwned;
use ww_si::Millis;

pub use describe::{MODE_LIMITED, MODE_OFF, MODE_ON, ModeDescriber, SWITCH_CUT, SWITCH_OFF, SWITCH_ON, StateDescriber};
pub use limits::Limits;
pub use off_after::{Countdown, OffAfter, clock_text, duration, next_change};

/// The shortest time between two values of one property.
const CHANGES_MIN: Millis<u32> = Millis::new(50);
/// The shortest and the longest time between two readings of the meter.
const READING_TIMES: (Millis<u32>, Millis<u32>) = (Millis::new(50), Millis::new(500));

/// Why the plug's switch and its cycles take nothing while the PD source runs.
pub const HELD: &str = "The PD source drives plug VBUS. Switch the source off first.";

/// Why the plug is off after the time that was set for it.
pub const TIME_UP: &str = "The time set for plug VBUS ran out, so the dongle switched it off.";

/// What the power switches last said.
#[derive(Debug, Clone, Default)]
pub struct Power {
    /// Whether the plug has VBUS.
    pub vbus: Option<VbusState>,
    /// How the plug's switch is driven.
    pub mode: Option<VbusMode>,
    /// The last limits of the plug's switch: a switch that is forced off no longer says them.
    pub limits: Limits,
    /// The time after which the plug goes off by itself.
    pub off_after: OffAfter,
    /// Whether the plug has the USB data lines.
    pub data: Option<DataPath>,
    /// Whether the header has VBUS.
    pub header_vbus: Option<VbusState>,
    /// How the header's switch is driven.
    pub header_mode: Option<VbusMode>,
    /// The last limits of the header's switch.
    pub header_limits: Limits,
    /// Whether the relay's contact is closed.
    pub relay: Option<bool>,
    /// What the PD source is set to: while it runs, it drives the plug's switch.
    pub pd_source: Option<PdSource>,
    /// What the meter reads beside the limits.
    pub meter: Meter,
}

impl Model for Power {
    async fn plan(_device: &Device) -> Result<Plan, Error> {
        Ok(Plan::new()
            .follow("plug", &["vbus", "vbus_mode", "vbus_off_after", "data"], CHANGES_MIN)
            .follow("plug.pd", &["source"], CHANGES_MIN)
            .follow("header", &["vbus_sw", "vbus_sw_mode", "relay"], CHANGES_MIN)
            .follow_beating("meter", &["reading", "totals"], READING_TIMES))
    }

    fn take(&mut self, value: &Value) -> Result<(), Error> {
        match value.name.as_str() {
            "plug.vbus" => read_into(&mut self.vbus, value),
            "plug.vbus_mode" => read_mode(&mut self.mode, &mut self.limits, value),
            "plug.vbus_off_after" => self.off_after.take(value),
            "plug.data" => read_into(&mut self.data, value),
            "plug.pd.source" => read_into(&mut self.pd_source, value),
            "header.vbus_sw" => read_into(&mut self.header_vbus, value),
            "header.vbus_sw_mode" => read_mode(&mut self.header_mode, &mut self.header_limits, value),
            "header.relay" => read_into(&mut self.relay, value),
            "meter.reading" => {
                self.off_after.beat(value.at);
                self.meter.take(value)
            }
            _ => self.meter.take(value),
        }
    }
}

/// Keeps `value` in `kept`.
pub(crate) fn read_into<T: DeserializeShrinkWrapOwned>(kept: &mut Option<T>, value: &Value) -> Result<(), Error> {
    *kept = Some(value.read()?);
    Ok(())
}

/// Keeps the mode in `value`, and its limits when it says some.
fn read_mode(kept: &mut Option<VbusMode>, limits: &mut Limits, value: &Value) -> Result<(), Error> {
    let mode: VbusMode = value.read()?;
    *limits = Limits::of(&mode).unwrap_or(*limits);
    *kept = Some(mode);
    Ok(())
}

impl Power {
    /// Whether the PD source drives the plug's switch: its mode, its limits and its cycles are refused then.
    pub fn is_held(&self) -> bool {
        matches!(self.pd_source, Some(PdSource::Source { .. }))
    }

    /// Whether the plug has VBUS.
    pub fn is_on(&self) -> bool {
        self.vbus == Some(VbusState::On)
    }

    /// Whether the computer's VBUS is above the voltage of `limits`, so the switch stays off.
    pub fn is_above(&self, limits: &Limits) -> bool {
        self.meter
            .reading
            .as_ref()
            .is_some_and(|reading| reading.vbus_in.to_f64() > limits.voltage.to_f64())
    }
}

/// What the guard cut a switch for, in two or three words: "over-current".
pub fn trip_word(trip: GuardTrip) -> &'static str {
    trip_texts(trip).0
}

/// What the guard cut a switch for, in a sentence.
pub fn trip_reason(trip: GuardTrip) -> &'static str {
    trip_texts(trip).1
}

/// `trip` in a few words, and in a sentence.
fn trip_texts(trip: GuardTrip) -> (&'static str, &'static str) {
    match trip {
        GuardTrip::OverVoltage => ("over-voltage", "VBUS went above the voltage limit."),
        GuardTrip::OverCurrent => ("over-current", "The current went above its limit."),
        GuardTrip::OverPower => ("over-power", "The power went above its limit."),
        GuardTrip::VbusAboveRating => ("VBUS above 22 V", "VBUS stayed above 22 V, more than the dongle is made for."),
        GuardTrip::HardwareOverCurrent => ("over the cut current", "The current went above the cut current of the dongle's settings."),
        GuardTrip::VbusChanged => ("VBUS changed", "The computer's VBUS moved by more than 2 V since the switch went on."),
        GuardTrip::ReversePower => ("reverse power", "The device's VBUS was above the computer's and would feed it."),
        GuardTrip::Unknown(_) => (
            "a reason this app does not know",
            "The dongle's firmware is newer than this app and gives a reason it does not know.",
        ),
    }
}

/// `state` of a switch in words: "on", "cut: over-current".
pub fn state_text(state: VbusState) -> String {
    match state {
        VbusState::Off => "off".to_owned(),
        VbusState::On => "on".to_owned(),
        VbusState::Fault => "fault: it went off on its own".to_owned(),
        VbusState::Tripped(trip) => format!("cut: {}", trip_word(trip)),
        VbusState::TimeUp => "off: its time ran out".to_owned(),
        VbusState::Unknown(_) => "a state this app does not know".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use portwright_api::MeterReading;
    use ww_si::{Ampere, Volt};

    fn told<T: wire_weaver::prelude::SerializeShrinkWrapOwned>(power: &mut Power, name: &str, value: &T) {
        power.take(&Value::of(name, None, value).expect("a value")).expect("a value of the right type");
    }

    #[test]
    fn a_switch_forced_off_keeps_its_last_limits() {
        let mut power = Power::default();
        told(&mut power, "plug.vbus_mode", &VbusMode::ForceOn { max_voltage: Volt::milli(9_000) });
        told(&mut power, "plug.vbus_mode", &VbusMode::ForceOff);
        assert_eq!(power.mode, Some(VbusMode::ForceOff));
        assert!((power.limits.voltage.to_f64() - 9.0).abs() < 1e-9);
        assert!((power.header_limits.voltage.to_f64() - 5.5).abs() < 1e-9);
    }

    #[test]
    fn the_source_holds_the_switch_only_while_it_runs() {
        let mut power = Power::default();
        assert!(!power.is_held());
        let source = PdSource::Source { max_current: Ampere::milli(3_000), sender_response: None };
        told(&mut power, "plug.pd.source", &source);
        assert!(power.is_held());
        told(&mut power, "plug.pd.source", &PdSource::Off);
        assert!(!power.is_held());
    }

    #[test]
    fn a_computer_above_the_limit_keeps_the_switch_off() {
        let mut power = Power::default();
        assert!(!power.is_above(&power.limits));
        let reading = MeterReading { vbus_in: Volt::milli(9_100), current: Ampere::milli(0) };
        told(&mut power, "meter.reading", &reading);
        assert!(power.is_above(&power.limits));
        assert!(!power.is_above(&power.limits.with_voltage(Volt::milli(12_000)).expect("it fits")));
    }

    #[test]
    fn each_switch_takes_its_own_state() {
        let mut power = Power::default();
        told(&mut power, "plug.vbus", &VbusState::On);
        told(&mut power, "header.vbus_sw", &VbusState::Tripped(GuardTrip::VbusChanged));
        told(&mut power, "header.relay", &true);
        assert!(power.is_on());
        assert_eq!(power.header_vbus.map(state_text).as_deref(), Some("cut: VBUS changed"));
        assert_eq!(power.relay, Some(true));
        assert_eq!(power.header_mode, None);
        told(&mut power, "header.vbus_sw_mode", &VbusMode::ForceOff);
        assert_eq!(power.header_mode, Some(VbusMode::ForceOff));
    }
}
