//! What the dongle refuses, in plain words.
//!
//! The firmware sends a typed refusal and its numbers, never text. [told] turns one into the words a panel shows: the
//! errors of the power switches, the PD source, VIO and the meter, and the holder or the reason inside a common error.
//! Every Portwright panel calls it, so one refusal reads the same everywhere.

use core::convert::Infallible;
use portwright_api::{ActionOutcome, Cause, Holder, MeterError, PdSourceError, PowerError, VioError};
use wire_weaver::call::{CallError, CommonCall, Error};
use ww_si::{Micros, Millis};

/// An error of the dongle's API that reads as plain words.
pub trait Words {
    /// The refusal as a panel shows it, without a full stop.
    fn words(&self) -> String;
}

/// `error` with the dongle's own refusal in words. What failed on the way keeps its kind, so a panel still tells what
/// another try may get past.
pub fn told<E: Words>(error: CallError<E>) -> CallError<String> {
    match error {
        CallError::Common(common) => CallError::Common(named(common)),
        error => error.map_api(|refusal| refusal.words()),
    }
}

/// As [told], for the error of a call or a property that declares no error type: what `set` and `call` give.
pub fn told_plain(error: Error) -> CallError<String> {
    told::<Infallible>(error.into())
}

/// `common` with its detail read as the dongle's [Cause]: "In use by the power meter".
fn named(common: CommonCall) -> CommonCall {
    match common.common().typed::<Cause>() {
        Ok(typed) => CommonCall::rendered(common.into_common(), typed.to_string()),
        // a detail of a newer firmware: as the client showed it
        Err(_) => common,
    }
}

/// The refusal of what has no refusals of its own.
impl Words for Infallible {
    fn words(&self) -> String {
        match *self {}
    }
}

impl Words for PowerError {
    // spirit-level: allow(function-complexity) one sentence per variant, a split would scatter them
    fn words(&self) -> String {
        match self {
            Self::OverVoltage { measured } => format!("VBUS is {:.2} V, over the allowed voltage", measured.to_f64()),
            Self::PdHoldsVbus => "The PD source drives the plug's VBUS".to_owned(),
            Self::NoMeasurement => "VBUS is not measured yet".to_owned(),
            Self::InvalidMode => "A limit must be above zero".to_owned(),
            Self::VoltageAbove { max } => format!("The allowed voltage can be up to {} V", max.to_f64()),
            Self::CurrentNotMeasured => "This switch's current is not measured, so it takes no limits".to_owned(),
            Self::CycleRunning => "A power cycle is running".to_owned(),
            Self::ForceOff => "The switch is off".to_owned(),
            Self::OffRange { min, max } => format!("The off time must be {} to {}", micros(*min), micros(*max)),
            Self::AfterRange { max } => format!("The delay can be up to {}", micros(*max)),
            Self::OffAfterRange { min, max } => {
                format!("The time until the plug goes off must be {} to {}", millis(*min), millis(*max))
            }
            Self::CurrentAbove { max } => format!("The current limit can be up to {} A", max.to_f64()),
            Self::CutCurrentRange { min, max } => {
                format!("The cut current must be {} to {} A", min.to_f64(), max.to_f64())
            }
            Self::ReversePower { plug, receptacle } => {
                let (plug, computer) = (plug.to_f64(), receptacle.to_f64());
                format!("The device's VBUS of {plug:.2} V is above the computer's {computer:.2} V and would feed it")
            }
            Self::ReverseMarginRange { min, max } => {
                format!("The margin against back flow must be {} to {} V", min.to_f64(), max.to_f64())
            }
            Self::Latched => "The switch was cut or forced off: switch it on here".to_owned(),
            Self::Unknown(number) => newer(*number),
        }
    }
}

impl Words for PdSourceError {
    // spirit-level: allow(function-complexity) one sentence per variant, a split would scatter them
    fn words(&self) -> String {
        match self {
            Self::InUse { by: Holder::Ucpd2 } => "The device on the plug supplies VBUS itself".to_owned(),
            Self::InUse { by } => format!("The plug's CC pins are in use by {by}"),
            Self::CurrentRange { min_ma, max_ma } => format!("The offered current must be {min_ma} to {max_ma} mA"),
            Self::SenderResponseRange { min, max } => {
                format!("The response time must be {} to {}", millis(*min), millis(*max))
            }
            Self::UnknownSetting => "The firmware does not know this setting".to_owned(),
            Self::ReceptacleBelowOffer => "The computer's VBUS is below the offer".to_owned(),
            Self::ReceptacleAboveOffer => "The computer's VBUS is above the offer".to_owned(),
            Self::OfferAboveCurrent => "The offer is above what the computer's port gives".to_owned(),
            Self::UnsafeOffer => "The offer is not safe".to_owned(),
            Self::ReversePower => "The device's VBUS is above the computer's and would feed it".to_owned(),
            Self::NoMeasurement => "VBUS is not measured yet".to_owned(),
            Self::PdSink => "The plug reads a charger until its VBUS is gone".to_owned(),
            Self::Unknown(number) => newer(*number),
        }
    }
}

impl Words for VioError {
    fn words(&self) -> String {
        match self {
            Self::Range { min, max } => format!("VIO must be {:.1} to {:.1} V", min.to_f64(), max.to_f64()),
            Self::Fixed { level } => format!("VIO is fixed at {:.1} V on this board", level.to_f64()),
            Self::Unknown(number) => newer(*number),
        }
    }
}

impl Words for MeterError {
    fn words(&self) -> String {
        match self {
            Self::WindowRange { min, max } => format!("The meter's window must be {} to {}", micros(*min), micros(*max)),
            Self::DeadbandInvalid => "The deadband must be a whole number of mV and mA".to_owned(),
            Self::CalibrationRange => "The calibration is out of range".to_owned(),
            Self::AlreadyCalibrated => "The meter is calibrated already: ask to replace it".to_owned(),
            Self::Unknown(number) => newer(*number),
        }
    }
}

/// Why the dongle refused what a press of its button asked for; `None` when it was done.
pub fn action_refusal(outcome: &ActionOutcome) -> Option<String> {
    match outcome {
        ActionOutcome::Done => None,
        ActionOutcome::Power(refusal) => Some(refusal.words()),
        ActionOutcome::Refused(cause) => Some(held(cause)),
        ActionOutcome::Unknown(number) => Some(newer(*number)),
    }
}

/// What `cause` holds back, in words: "In use by the power meter". A cause of a newer firmware reads as one.
pub fn held(cause: &Cause) -> String {
    match cause {
        Cause::Unknown(_) => "In use by something this version of the app does not know".to_owned(),
        Cause::PlugCan | Cause::HeaderCan | Cause::HeaderSwd => format!("In use by {cause}"),
        Cause::Holder(holder) => format!("In use by {holder}"),
        cause => cause.to_string(),
    }
}

/// The refusal `number` that this version of the app has no words for.
fn newer(number: u32) -> String {
    format!("The dongle's firmware is newer than this app: refusal {number}")
}

/// A time in its largest whole unit: `0 s`, `10 µs`, `250 ms`, `5 s`.
fn micros(time: Micros<u32>) -> String {
    let time = time.get();
    if time.is_multiple_of(1_000) {
        millis(Millis::new(time / 1_000))
    } else {
        format!("{time} µs")
    }
}

/// A time in its largest whole unit: `0 s`, `250 ms`, `5 s`, `24 h`.
fn millis(time: Millis<u32>) -> String {
    let time = time.get();
    if time > 0 && time.is_multiple_of(3_600_000) {
        format!("{} h", time / 3_600_000)
    } else if time.is_multiple_of(1_000) {
        format!("{} s", time / 1_000)
    } else {
        format!("{time} ms")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wire_weaver::call::ErrorKind;
    use wire_weaver::prelude::{CommonErrorOwned, DetailOwned};
    use ww_si::Volt;

    #[test]
    fn a_refusal_names_its_limits_in_whole_units() {
        let off = PowerError::OffRange { min: Micros::new(10), max: Micros::new(60_000_000) };
        assert_eq!(off.words(), "The off time must be 10 µs to 60 s");
        let window = MeterError::WindowRange { min: Micros::new(1_000), max: Micros::new(1_000_000) };
        assert_eq!(window.words(), "The meter's window must be 1 ms to 1 s");
        assert_eq!(
            PowerError::VoltageAbove { max: Volt::milli(21_000) }.words(),
            "The allowed voltage can be up to 21 V"
        );
        let after = PowerError::OffAfterRange { min: Millis::new(1_000), max: Millis::new(86_400_000) };
        assert_eq!(after.words(), "The time until the plug goes off must be 1 s to 24 h");
        assert!(PowerError::Unknown(99).words().ends_with("refusal 99"));
    }

    #[test]
    fn a_failure_on_the_way_keeps_its_kind() {
        let gone = told::<PowerError>(CallError::Unavailable(None));
        assert_eq!(gone.kind(), Some(ErrorKind::Unavailable));
        let refused = told(CallError::Api(PowerError::ForceOff));
        assert_eq!(refused.to_string(), "The switch is off");
    }

    #[test]
    fn an_error_without_a_type_names_the_holder_too() {
        let by = DetailOwned::Typed(Cause::Holder(Holder::Meter));
        let in_use = CommonErrorOwned::InUse { by }.to_raw().expect("it encodes");
        let refused = told_plain(Error::common(in_use)).to_string();
        assert!(refused.contains(&Holder::Meter.to_string()), "{refused}");
        let gone = told_plain(Error::unavailable("the device left"));
        assert_eq!(gone.kind(), Some(ErrorKind::Unavailable));
    }

    #[test]
    fn a_press_of_the_button_says_why_nothing_happened() {
        assert_eq!(action_refusal(&ActionOutcome::Done), None);
        let latched = action_refusal(&ActionOutcome::Power(PowerError::Latched)).expect("a refusal");
        assert!(latched.contains("switch it on here"), "{latched}");
        let unknown = held(&Cause::Unknown(250));
        assert!(unknown.contains("does not know"), "{unknown}");
    }
}
