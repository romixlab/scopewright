//! The button, the switch, the hub and the SWD session (TL-2).

mod describe;

use crate::words;
use portwright_api::{
    ActionOutcome, ButtonAction, ButtonState, Hertz, HubLoss, HubState, InputEvent, Orientation, SwdMode, SwdSession, SwitchPosition,
};
use sw_tree::live::{Model, Plan};
use sw_tree::typed::{Device, Value};
use wire_weaver::call::Error;
use ww_si::Millis;

/// The shortest time between two values of one property.
const CHANGES_MIN: Millis<u32> = Millis::new(50);

/// What the inputs last said.
#[derive(Debug, Clone, Default)]
pub struct Inputs {
    /// The button.
    pub button: Option<ButtonState>,
    /// The slide switch.
    pub switch: Option<SwitchPosition>,
    /// What a press of the button does.
    pub action: Option<ButtonAction>,
    /// What the last press did with the action that is set; `None` before the first one.
    pub acted: Option<Acted>,
    /// The USB hub.
    pub hub: Option<HubState>,
    /// The debugger's session.
    pub session: Option<SwdSession>,
    /// How the SWD lines are driven.
    pub mode: Option<SwdMode>,
}

/// What a press of the button did.
#[derive(Debug, Clone, PartialEq)]
pub struct Acted {
    /// The action it asked for.
    pub action: ButtonAction,
    /// What came of it.
    pub outcome: ActionOutcome,
}

impl Acted {
    /// Why the press did nothing; `None` when it was done.
    pub fn refusal(&self) -> Option<String> {
        words::action_refusal(&self.outcome)
    }
}

impl Model for Inputs {
    async fn plan(_device: &Device) -> Result<Plan, Error> {
        Ok(Plan::new()
            .follow("inputs", &["button", "switch"], CHANGES_MIN)
            .follow("hub", &["state"], CHANGES_MIN)
            .follow("swd", &["session"], CHANGES_MIN)
            .read("inputs.button_action")
            .read("swd.mode")
            .open("inputs.events"))
    }

    fn take(&mut self, value: &Value) -> Result<(), Error> {
        match value.name.split_once('.') {
            Some(("inputs", member)) => self.take_input(member, value),
            Some(("hub", member)) => self.take_hub(member, value),
            Some(("swd", member)) => self.take_swd(member, value),
            _ => Ok(()),
        }
    }
}

impl Inputs {
    /// Takes a value of the button and the switch.
    fn take_input(&mut self, member: &str, value: &Value) -> Result<(), Error> {
        match member {
            "button" => self.button = Some(value.read()?),
            "switch" => self.switch = Some(value.read()?),
            "button_action" => self.set_action(value.read()?),
            "events" => self.happened(value.read()?),
            _ => {}
        }
        Ok(())
    }

    /// Takes a value of the USB hub.
    fn take_hub(&mut self, member: &str, value: &Value) -> Result<(), Error> {
        if member == "state" {
            self.hub = Some(value.read()?);
        }
        Ok(())
    }

    /// Takes a value of the SWD session.
    fn take_swd(&mut self, member: &str, value: &Value) -> Result<(), Error> {
        match member {
            "session" => self.session = Some(value.read()?),
            "mode" => self.mode = Some(value.read()?),
            _ => {}
        }
        Ok(())
    }

    /// Takes the action that is set; what a press did with another one is no longer of use.
    fn set_action(&mut self, action: ButtonAction) {
        if self.acted.as_ref().is_some_and(|acted| acted.action != action) {
            self.acted = None;
        }
        self.action = Some(action);
    }

    /// Takes one event. Button and switch come as properties too, so only what a press did is kept.
    fn happened(&mut self, event: InputEvent) {
        if let InputEvent::Acted { action, outcome } = event {
            self.acted = Some(Acted { action, outcome });
        }
    }
}

/// Where the slide switch is, in words.
pub fn switch_word(at: SwitchPosition) -> &'static str {
    match at {
        SwitchPosition::A => "at A",
        SwitchPosition::B => "at B",
    }
}

/// Why the hub was lost, in words.
pub fn loss_words(cause: HubLoss) -> &'static str {
    match cause {
        HubLoss::DeviceDropped => "the computer dropped the dongle",
        HubLoss::I2cProbe => "the hub was silent on I2C",
        HubLoss::Requested => "a reset was asked for",
        HubLoss::Unknown(_) => "for a reason this app does not know",
    }
}

/// How often the hub was lost and came back since power-on, in words.
pub fn recovery_words(recoveries: u32) -> String {
    match recoveries {
        0 => "never lost".to_owned(),
        1 => "came back once".to_owned(),
        times => format!("came back {times} times"),
    }
}

/// Which contact of the plug carries which SWD line.
pub fn swd_lines(orientation: Orientation) -> &'static str {
    match orientation {
        Orientation::Auto => "found at the connect",
        Orientation::Normal => "SWCLK on SBU1, SWDIO on SBU2",
        Orientation::Swapped => "SWDIO on SBU1, SWCLK on SBU2",
    }
}

/// A clock in words: `400 kHz`, `4.0 MHz`.
pub fn clock_words(clock: &Hertz) -> String {
    let clock = clock.to_f64();
    if clock < 1e6 {
        format!("{:.0} kHz", clock / 1e3)
    } else {
        format!("{:.1} MHz", clock / 1e6)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use portwright_api::PowerError;
    use ww_si::Second;

    fn refused(action: ButtonAction) -> Value {
        let event = InputEvent::Acted { action, outcome: ActionOutcome::Power(PowerError::Latched) };
        Value::of("inputs.events", Some(Second::base(3.0)), &event).expect("an event")
    }

    #[test]
    fn a_refused_press_keeps_its_reason() {
        let mut inputs = Inputs::default();
        inputs.take(&refused(ButtonAction::ToggleVbus)).expect("an event");
        let refusal = inputs.acted.and_then(|acted| acted.refusal()).expect("a refusal");
        assert!(refusal.contains("switch it on here"), "{refusal}");
    }

    #[test]
    fn what_a_press_did_is_dropped_with_its_action() {
        let mut inputs = Inputs::default();
        inputs.take(&refused(ButtonAction::ToggleVbus)).expect("an event");
        let set = |action: ButtonAction| Value::of("inputs.button_action", None, &action).expect("an action");
        inputs.take(&set(ButtonAction::ToggleVbus)).expect("an action");
        assert!(inputs.acted.is_some(), "the same action read again keeps it");
        inputs.take(&set(ButtonAction::Off)).expect("an action");
        assert_eq!(inputs.acted, None);
    }

    #[test]
    fn a_press_without_an_action_leaves_no_outcome() {
        let mut inputs = Inputs::default();
        let pressed = Value::of("inputs.events", None, &InputEvent::Pressed).expect("an event");
        inputs.take(&pressed).expect("an event");
        assert_eq!(inputs.acted, None);
    }

    #[test]
    fn a_hub_that_came_back_is_counted_in_words() {
        let said = [0, 1, 3].map(recovery_words);
        assert_eq!(said, ["never lost", "came back once", "came back 3 times"]);
    }
}
