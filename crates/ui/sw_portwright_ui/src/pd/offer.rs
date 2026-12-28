//! What the source offers: the current and how long it waits for an answer, and what the device made of it.

use super::control;
use egui::Ui;
use exact_units::units::Ampere as AmpereUnit;
use exact_units::{Prefix, Unit as _};
use portwright_api::{PdSource, PdState};
use sw_device_panels::DevicePanel;
use sw_portwright::pd::Pd;
use sw_portwright::send::{self, NotSendable};
use ve_device::{Dip, Kind, LimitBar, Live, Number, Section, State, Value, row_with, sign};
use ww_si::{Ampere, Millis, Second};

/// The room of a row's name.
const NAME: f32 = 100.0;
/// The room of a bar that sets a value.
const BAR: f32 = 160.0;
/// The room of a value's digits: `0.448`.
const DIGITS: f32 = 45.0;
/// The least and the most the dongle offers, in amperes.
const OFFERS: (f64, f64) = (0.1, 3.0);
/// The steps of an offer in one ampere: 0.05 A each.
const STEPS_PER_AMPERE: f64 = 20.0;
/// Where the guard cuts VBUS, as a share of the offer. The firmware's own, which it does not report.
const GUARD: f64 = 1.25;
/// What the guard's value is called.
const GUARD_NAME: &str = "guard cuts at";
/// How long the standard lets a device take for its answer.
const STANDARD_ANSWER: Millis<u32> = Millis::new(30);
/// Offers nearer to each other than this, in amperes and in seconds, are the same.
const HALF_A_MILLI: f64 = 0.000_5;
/// The longest time the dongle waits for an answer.
const LONGEST_ANSWER: Millis<u32> = Millis::new(1_000);

/// An offer of the source at 5 V.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Offer {
    current: Ampere,
    /// How long the source waits for an answer; `None` for the standard's time.
    answer: Option<Second>,
}

impl Default for Offer {
    fn default() -> Self {
        Self { current: Ampere::milli(500_u32), answer: None }
    }
}

impl Offer {
    /// The offer `source` runs with; `None` while it is off.
    pub(super) fn of(source: &PdSource) -> Option<Self> {
        match source {
            PdSource::Source { max_current, sender_response } => Some(Self { current: *max_current, answer: *sender_response }),
            _ => None,
        }
    }

    /// The source that makes this offer. Its numbers may come from the dongle, set by another program.
    pub(super) fn source(&self) -> Result<PdSource, NotSendable> {
        Ok(PdSource::Source {
            max_current: send::amps(self.current)?,
            sender_response: self.answer.map(|answer| send::secs(answer)).transpose()?,
        })
    }

    /// What a device without PD may draw: the CC line tells it one of three currents.
    pub(super) fn allowed_without_pd(&self) -> &'static str {
        if self.current < Ampere::milli(1_500_u32) {
            "0.9 A"
        } else if self.current < Ampere::milli(3_000_u32) {
            "1.5 A"
        } else {
            "3 A"
        }
    }

    /// How long the source waits for an answer, in seconds.
    fn waits(&self) -> f64 {
        self.answer.unwrap_or(Second::from(STANDARD_ANSWER)).to_f64()
    }

    /// Whether `other` offers the same to the milliampere and the millisecond: another program may have set the
    /// source with numbers that are a rounding away.
    fn is_same_as(&self, other: &Self) -> bool {
        let is_near = |one: f64, two: f64| (one - two).abs() < HALF_A_MILLI;
        is_near(self.current.to_f64(), other.current.to_f64()) && is_near(self.waits(), other.waits())
    }

    /// This offer with the current `wanted` in amperes, on the nearest step.
    fn with_current(&self, wanted: f64) -> Result<Self, NotSendable> {
        let wanted = send::amps(Ampere::base(wanted))?.to_f64();
        let stepped = (wanted.clamp(OFFERS.0, OFFERS.1) * STEPS_PER_AMPERE).round() / STEPS_PER_AMPERE;
        Ok(Self { current: send::amps(Ampere::base(stepped))?, ..self.clone() })
    }

    /// This offer with the time `wanted` in seconds for an answer, in whole milliseconds.
    fn with_answer(&self, wanted: f64) -> Result<Self, NotSendable> {
        let answer = send::secs(Second::base((wanted * 1e3).round() / 1e3))?;
        Ok(Self {
            answer: (answer > Second::from(STANDARD_ANSWER)).then_some(answer),
            ..self.clone()
        })
    }
}

/// `value` in amperes, as an offer is written.
pub(super) fn amps(value: Option<f64>) -> Number {
    Number::of(value, AmpereUnit::EXPR, Prefix::Unit, 2)
}

/// The offer and what the device took of it; gives back a new offer that was asked for, or why it cannot be sent.
pub(super) fn section(ui: &mut Ui, device: &DevicePanel<Pd>, offer: &Offer) -> Option<Result<Offer, NotSendable>> {
    Section::new(sign::POWER, "Offer").fact(fact(device.model().state.as_ref())).show(ui, |ui| {
        let current = current(ui, device, offer);
        numbers(ui, device, offer);
        let answer = answer(ui, device, offer);
        // a click that changes nothing must not start the source over
        current.or(answer).filter(|wanted| !wanted.as_ref().is_ok_and(|wanted| wanted.is_same_as(offer)))
    })
}

/// How the offer stands with the device.
fn fact(state: Option<&PdState>) -> &'static str {
    match state {
        None => "",
        Some(PdState::Off) => "sent when the source starts",
        Some(PdState::Unattached) => "sent when a device comes",
        // the state does not say whether the offer went out: VBUS comes on before it
        Some(PdState::Attached { .. }) => "no answer yet",
        Some(PdState::Contract { .. }) => "taken",
        Some(PdState::Failed { .. }) => "not sent",
        Some(_) => "sent",
    }
}

/// The offered current, with the drawn one on the same scale.
fn current(ui: &mut Ui, device: &DevicePanel<Pd>, offer: &Offer) -> Option<Result<Offer, NotSendable>> {
    let pd = device.model();
    let about = if pd.cc().is_some() {
        "From 0.1 to 3 A at 5 V. A new offer cuts VBUS for 1 s and starts over."
    } else {
        "From 0.1 to 3 A at 5 V."
    };
    let offered = pd.source.as_ref().map(|_| offer.current.to_f64());
    let live = Live { now: pd.drawn().map(|drawn| drawn.to_f64()), ..Live::default() };
    let wanted = row_with(ui, "offered", NAME, |ui| {
        let bar = LimitBar::new("Offered current", about, Kind::Contract, 0.0..=OFFERS.1).limit(offered).live(live);
        let asked = bar
            .written(|value| amps(Some(value)))
            .width(crate::rest(ui, BAR, DIGITS + crate::UNIT))
            .state(control(device))
            .show(ui);
        ui.add(
            Value::new("offered", about, amps(asked.held.or(offered)))
                .digits_width(DIGITS)
                .state(device.state()),
        );
        asked.wanted
    });
    Some(offer.with_current(wanted?))
}

/// What the device took, draws and could use, and where the guard cuts.
fn numbers(ui: &mut Ui, device: &DevicePanel<Pd>, offer: &Offer) {
    let pd = device.model();
    let contract = pd.contract();
    let taken = contract.map(|contract| contract.operating_current);
    let could_use = contract.map(|contract| contract.max_current);
    let guard = pd.source.as_ref().map(|_| offer.current.to_f64() * GUARD);
    let is_guarding = pd.source.as_ref().and_then(Offer::of).is_some();
    let drawn = Number::of(pd.drawn().map(|drawn| drawn.to_f64()), AmpereUnit::EXPR, Prefix::Unit, 3);
    let more = match device.state() {
        State::Ready if could_use > taken => State::warning("more", "It took less than it could use."),
        state => state,
    };
    let values = [
        ("taken", "The current of the contract.", amps(taken.map(|taken| taken.to_f64())), device.state()),
        ("drawn now", "Measured in the dongle.", drawn, device.state()),
        ("could use", "What the device said in its request.", amps(could_use.map(|most| most.to_f64())), more),
        (GUARD_NAME, "Above the offer plus 25 % the guard cuts VBUS.", amps(guard), device.state()),
    ];
    ui.columns(values.len(), |columns| {
        for (ui, (name, about, number, state)) in columns.iter_mut().zip(values) {
            ui.weak(name);
            let value = Value::new(name, about, number).digits_width(DIGITS).state(state);
            // while the source is off, the guard's value is only what it will be
            let is_faint = name == GUARD_NAME && !is_guarding;
            ui.add(if is_faint { value.quiet() } else { value });
        }
    });
}

/// How long the source waits for the device's answer to its offer.
fn answer(ui: &mut Ui, device: &DevicePanel<Pd>, offer: &Offer) -> Option<Result<Offer, NotSendable>> {
    let about = "The standard says 30 ms. Longer is a test setting for slow devices.";
    let [standard, longest] = [STANDARD_ANSWER, LONGEST_ANSWER].map(|time| Second::from(time).to_f64());
    let waits = offer.waits();
    let state = match control(device) {
        State::Ready if offer.answer.is_some() => State::warning("test", "Longer than the standard's 30 ms."),
        state => state,
    };
    let wanted = row_with(ui, "waits for answer", NAME, |ui| {
        let ticks = [(standard, "30 ms"), (0.1, "100 ms"), (longest, "1 s")];
        let dip = Dip::new("Waits for an answer", about, waits, standard..=longest).line(Some(Kind::Contract), false);
        let asked = dip.ticks(&ticks).width(crate::rest(ui, BAR, DIGITS + crate::UNIT)).state(state.clone()).show(ui);
        let shown = device.model().source.as_ref().map(|_| asked.held.unwrap_or(waits));
        ui.add(Value::new("answer within", about, Number::secs(shown)).digits_width(DIGITS).state(state));
        asked.wanted
    });
    Some(offer.with_answer(wanted?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use portwright_api::CcPolarity;

    #[test]
    fn an_offer_that_is_no_number_is_refused() {
        let offer = Offer::default();
        assert_eq!(offer.with_current(f64::NAN), Err(NotSendable::NotANumber { what: "current" }));
        assert_eq!(offer.with_current(f64::INFINITY), Err(NotSendable::Infinite { what: "current" }));
        assert_eq!(offer.with_answer(f64::NAN), Err(NotSendable::NotANumber { what: "time" }));
        let set_elsewhere = Offer { current: Ampere::base(f32::NAN), answer: None };
        assert!(set_elsewhere.source().is_err());
    }

    #[test]
    fn a_rounding_is_no_new_offer() {
        let set_elsewhere = Offer {
            current: Ampere::base(0.55_f32),
            answer: Some(Second::base(0.03_f32)),
        };
        let picked = Offer { current: Ampere::milli(550_u32), answer: None };
        assert!(picked.is_same_as(&set_elsewhere));
        assert!(!picked.is_same_as(&Offer { current: Ampere::milli(551_u32), ..picked.clone() }));
        assert!(!picked.is_same_as(&Offer { answer: Some(Second::milli(31_u32)), ..picked.clone() }));
    }

    #[test]
    fn a_device_that_was_only_found_has_no_offer_said_to_be_sent() {
        let cc = CcPolarity::Cc1;
        assert_eq!(fact(Some(&PdState::Attached { cc })), "no answer yet");
        assert_eq!(fact(Some(&PdState::NoPd { cc })), "sent");
    }
}
