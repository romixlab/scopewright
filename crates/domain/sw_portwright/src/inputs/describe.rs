//! The events of the inputs, the hub's phases and the SWD session, as the timeline and an agent read them (AI-20).

use super::{clock_words, loss_words, recovery_words, swd_lines, switch_word};
use crate::words;
use portwright_api::{ActionOutcome, ButtonAction, HubPhase, HubState, InputEvent, SwdSession};
use std::sync::Arc;
use sw_describe::{Describe, Description, FieldValue, Holds, ItemKind, Linked};
use wire_weaver::shrink_wrap::DeserializeShrinkWrapOwned;
use ww_si::Second;

/// Class of what is as usual.
const USUAL: u8 = 0;
/// Class of what is under way.
const UNDER_WAY: u8 = 1;
/// Class of a refusal or a loss.
const TROUBLE: u8 = 2;

/// Tells the items of the dongle's type `T`.
struct Tells<T> {
    path: &'static str,
    holds: Holds,
    tell: fn(&T) -> Description,
}

impl<T: DeserializeShrinkWrapOwned + 'static> Describe for Tells<T> {
    fn kind(&self) -> ItemKind {
        ItemKind { krate: "portwright_api", path: self.path }
    }

    fn holds(&self) -> Option<Holds> {
        Some(self.holds)
    }

    fn describe(&self, payload: &[u8], _flags: u32, _digits: u8) -> Option<Description> {
        T::from_ww_bytes_owned(payload).ok().map(|item| (self.tell)(&item))
    }
}

/// The describer of the input events.
const EVENTS: Tells<InputEvent> = Tells {
    path: "InputEvent",
    holds: Holds {
        text: "button and switch",
        hover: "Each press and release of the button, each move of the switch, and what a press did.",
    },
    tell: event,
};

/// The describer of the hub's states.
const HUB: Tells<HubState> = Tells {
    path: "HubState",
    holds: Holds {
        text: "USB hub",
        hover: "The phases of the dongle's USB hub: reset, configuring, attached, lost.",
    },
    tell: hub,
};

/// The describer of the SWD session.
const SESSION: Tells<SwdSession> = Tells {
    path: "SwdSession",
    holds: Holds {
        text: "SWD session",
        hover: "When a debugger was connected through the dongle, and at which clock.",
    },
    tell: session,
};

inventory::submit!(Linked { make: || Arc::new(EVENTS) });
inventory::submit!(Linked { make: || Arc::new(HUB) });
inventory::submit!(Linked { make: || Arc::new(SESSION) });

/// An input event.
fn event(event: &InputEvent) -> Description {
    match event {
        InputEvent::Pressed => plain("button pressed", "pressed", USUAL),
        InputEvent::Released { held } => {
            let mut told = Description::new(format!("button released after {}", held_text(held)), "released".to_owned(), USUAL);
            told.row("held", held_text(held));
            told.field("held", FieldValue::Number { value: held.to_f64(), unit: "s".into() });
            told
        }
        InputEvent::Switched { to } => {
            let at = switch_word(*to);
            Description::new(format!("switch {at}"), at.to_owned(), USUAL)
        }
        InputEvent::Acted { action, outcome } => acted(*action, outcome),
        InputEvent::Unknown(number) => unknown("event", *number),
    }
}

/// What a press did, or why it did nothing.
fn acted(action: ButtonAction, outcome: &ActionOutcome) -> Description {
    let asked = action_words(action);
    let refusal = words::action_refusal(outcome);
    let (line, class) = match &refusal {
        Some(why) => (format!("button refused: {why}"), TROUBLE),
        None => (format!("button did: {asked}"), USUAL),
    };
    let mut told = Description::new(line, asked.to_owned(), class);
    told.row("action", asked.to_owned());
    told.text("action", asked.to_owned());
    if let Some(why) = refusal {
        told.row("refused", why).mark();
    }
    told
}

/// What a press asks for, in words.
fn action_words(action: ButtonAction) -> &'static str {
    match action {
        ButtonAction::Off => "nothing",
        ButtonAction::ToggleVbus => "switch plug VBUS",
        ButtonAction::CycleVbus => "cycle plug VBUS",
        ButtonAction::ToggleData => "switch the USB data lines",
        ButtonAction::Unknown(_) => "an action this app does not know",
    }
}

/// A state of the hub.
fn hub(state: &HubState) -> Description {
    let (phase, class) = match state.phase {
        HubPhase::Reset => ("reset", UNDER_WAY),
        HubPhase::Configuring => ("configuring", UNDER_WAY),
        HubPhase::Attached => ("attached", USUAL),
        HubPhase::Lost => ("lost", TROUBLE),
        HubPhase::Unknown(number) => return unknown("hub phase", number),
    };
    let mut told = plain(&format!("hub {phase}"), phase, class);
    told.text("phase", phase.to_owned());
    told.row("since power-on", recovery_words(state.recoveries));
    told.field("recoveries", FieldValue::Integer { value: state.recoveries.into(), unit: "".into() });
    if let Some(cause) = state.last_cause {
        told.row("last loss", loss_words(cause).to_owned());
    }
    told
}

/// A state of the SWD session.
fn session(session: &SwdSession) -> Description {
    match session {
        SwdSession::Idle => plain("no debugger", "idle", USUAL),
        SwdSession::Connected { clock, orientation } => {
            let clock_text = clock_words(clock);
            let mut told = Description::new(format!("SWD {clock_text}"), "SWD".to_owned(), UNDER_WAY);
            told.row("clock", clock_text);
            told.field("clock", FieldValue::Number { value: clock.to_f64(), unit: "Hz".into() });
            told.row("lines", swd_lines(*orientation).to_owned());
            told
        }
        SwdSession::Unknown(number) => unknown("SWD session", *number),
    }
}

/// An item told by its line alone.
fn plain(line: &str, short: &str, class: u8) -> Description {
    Description::new(line.to_owned(), short.to_owned(), class)
}

/// A variant of a newer firmware.
fn unknown(what: &str, number: u32) -> Description {
    Description::new(format!("{what} {number}, unknown to this app"), what.to_owned(), USUAL)
}

/// How long the button was held: `120 ms`, `2.5 s`.
fn held_text(held: &Second) -> String {
    let held = held.to_f64();
    if held < 1.0 {
        format!("{:.0} ms", held * 1e3)
    } else {
        format!("{held:.1} s")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use portwright_api::{Hertz, HubLoss, Orientation, PowerError, SwitchPosition};
    use sw_describe::Describers;
    use wire_weaver::shrink_wrap::SerializeShrinkWrapOwned;

    /// `item` as the describer linked for the type at `path` tells it.
    fn told<T: SerializeShrinkWrapOwned>(path: &str, item: &T) -> Description {
        let mut all = Describers::default();
        all.register_linked();
        let bytes = item.to_ww_bytes_owned().expect("the item encodes");
        let describer = all.of("portwright_api", path).expect("a describer");
        describer.describe(&bytes, 0, 3).expect("an item of the type")
    }

    #[test]
    fn button_and_switch_events_are_told_in_words() {
        let released = told("InputEvent", &InputEvent::Released { held: Second::milli(120_u8) });
        assert_eq!(released.line, "button released after 120 ms");
        let switched = told("InputEvent", &InputEvent::Switched { to: SwitchPosition::B });
        assert_eq!(switched.line, "switch at B");
    }

    #[test]
    fn a_refused_press_is_trouble_with_its_reason() {
        let outcome = ActionOutcome::Power(PowerError::ForceOff);
        let refused = told("InputEvent", &InputEvent::Acted { action: ButtonAction::CycleVbus, outcome });
        assert_eq!(refused.line, "button refused: The switch is off");
        assert_eq!(refused.class, TROUBLE);
        let done = InputEvent::Acted { action: ButtonAction::CycleVbus, outcome: ActionOutcome::Done };
        assert_eq!(told("InputEvent", &done).line, "button did: cycle plug VBUS");
    }

    #[test]
    fn a_lost_hub_is_trouble_with_its_cause() {
        let state = HubState {
            phase: HubPhase::Lost,
            recoveries: 2,
            last_cause: Some(HubLoss::I2cProbe),
        };
        let lost = told("HubState", &state);
        assert_eq!((lost.line.as_str(), lost.class), ("hub lost", TROUBLE));
        let cause = lost.rows().iter().find(|row| row.name == "last loss").expect("the cause");
        assert_eq!(cause.text, "the hub was silent on I2C");
    }

    #[test]
    fn a_session_is_told_by_its_clock() {
        let clock = Hertz::base(4_000_000_u32);
        let connected = told("SwdSession", &SwdSession::Connected { clock, orientation: Orientation::Normal });
        assert_eq!(connected.line, "SWD 4.0 MHz");
        assert_eq!(told("SwdSession", &SwdSession::Idle).line, "no debugger");
    }

    #[test]
    fn a_payload_of_no_item_is_not_told() {
        assert!(EVENTS.describe(&[], 0, 3).is_none());
    }
}
