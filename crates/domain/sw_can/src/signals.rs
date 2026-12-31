//! What a DBC file makes of the frames, as a person and an agent read it (CAN-6): a message with its signals, and the state
//! of a signal with named values. The numbers of a signal are told by their type alone, so a timeline draws them as a curve.

use std::sync::Arc;
use sw_can_items::ITEMS_CRATE;
use sw_can_items::{CAN_MESSAGE_PATH, CanMessageOwned, CanProblem, CanSignalOwned, RawNumber, SIGNAL_STATE_PATH, SignalStateOwned};
use sw_describe::{DECIMALS, Describe, Description, FieldValue, Holds, ItemKind};
use ww_api::prelude::DeserializeShrinkWrapOwned as _;

/// Class of a message that is as the file describes it, and of a state the file names.
pub const AS_DESCRIBED: u8 = 0;
/// Class of a message that lacks signals, and of a state without a name.
pub const NOT_DESCRIBED: u8 = 1;

inventory::submit!(sw_describe::Linked { make: || Arc::new(MessageDescriber) });
inventory::submit!(sw_describe::Linked { make: || Arc::new(StateDescriber) });

/// Tells a [CanMessageOwned].
#[derive(Clone, Copy, Debug, Default)]
pub struct MessageDescriber;

impl Describe for MessageDescriber {
    fn kind(&self) -> ItemKind {
        ItemKind { krate: ITEMS_CRATE, path: CAN_MESSAGE_PATH }
    }

    fn holds(&self) -> Option<Holds> {
        Some(Holds {
            text: "CAN messages",
            hover: "Each frame that the DBC file describes, with its signals in their units.",
        })
    }

    fn describe(&self, payload: &[u8], _flags: u32, _digits: u8) -> Option<Description> {
        let message = CanMessageOwned::from_ww_bytes_owned(payload).ok()?;
        let name = message.name.to_string();
        let class = if message.problem.is_some() { NOT_DESCRIBED } else { AS_DESCRIBED };
        let signals: Vec<_> = message.signals.iter().map(signal_text).collect();
        let line = format!("{name} {}", signals.join(", "));
        let mut told = Description::new(line.trim_end().to_owned(), name.clone(), class).titled(name.clone()).like(name);
        told.row("id", crate::id_text(message.id)).in_title();
        if let Some(problem) = message.problem {
            told.row("problem", problem_text(problem)).mark();
            told.text("problem", problem_text(problem));
        }
        for signal in message.signals.iter() {
            let value = match &signal.label {
                Some(label) => FieldValue::Text(label.to_string()),
                None => FieldValue::Number { value: signal.value, unit: signal.unit.to_string().into() },
            };
            let row = told.measured(signal.name.to_string(), value, DECIMALS);
            if signal.outside {
                row.mark();
            }
        }
        Some(told)
    }
}

/// `Speed 800 rpm`, `State Running`.
fn signal_text(signal: &CanSignalOwned) -> String {
    match &signal.label {
        Some(label) => format!("{} {}", signal.name.as_str(), label.as_str()),
        None => format!("{} {} {}", signal.name.as_str(), signal.value, signal.unit.as_str()).trim_end().to_owned(),
    }
}

fn problem_text(problem: CanProblem) -> String {
    match problem {
        CanProblem::Short { wanted, got } => format!("the frame has {got}, the file says {wanted}"),
        CanProblem::TooLong => "its signals together are too long to keep".to_owned(),
        CanProblem::Unknown(_) => "a newer app found it wrong".to_owned(),
    }
}

/// Tells a [SignalStateOwned].
#[derive(Clone, Copy, Debug, Default)]
pub struct StateDescriber;

impl Describe for StateDescriber {
    fn kind(&self) -> ItemKind {
        ItemKind { krate: ITEMS_CRATE, path: SIGNAL_STATE_PATH }
    }

    fn holds(&self) -> Option<Holds> {
        Some(Holds {
            text: "states of a CAN signal",
            hover: "The state a signal is in, by its name in the DBC file, until the next.",
        })
    }

    fn describe(&self, payload: &[u8], _flags: u32, _digits: u8) -> Option<Description> {
        let state = SignalStateOwned::from_ww_bytes_owned(payload).ok()?;
        let raw = match state.raw {
            RawNumber::Unsigned(raw) => raw.to_string(),
            RawNumber::Signed(raw) => raw.to_string(),
            RawNumber::Float(raw) => raw.to_string(),
            RawNumber::Unknown(_) => "?".to_owned(),
        };
        let (name, class) = match state.label {
            Some(label) => (label.into_inner(), AS_DESCRIBED),
            None => (raw.clone(), NOT_DESCRIBED),
        };
        let mut told = Description::new(name.clone(), name.clone(), class).titled(name.clone()).like(name.clone());
        told.row("number", raw);
        told.text("state", name);
        Some(told)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ww_api::prelude::MaxLen;
    use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
    use ww_can_bus::CanId;

    fn text<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
        MaxLen::new(text.to_owned()).expect("short")
    }

    fn signal(name: &str, value: f64, unit: &str, label: Option<&str>) -> CanSignalOwned {
        CanSignalOwned {
            name: text(name),
            raw: RawNumber::Unsigned(0),
            value,
            unit: text(unit),
            label: label.map(text),
            outside: false,
        }
    }

    #[test]
    fn a_message_is_told_with_its_signals() {
        let message = CanMessageOwned {
            id: CanId::standard(256).expect("11 bits"),
            name: text("Engine"),
            signals: MaxLen::new(vec![signal("Speed", 800.0, "rpm", None), signal("State", 2.0, "", Some("Running"))]).expect("two"),
            problem: None,
        };
        let bytes = message.to_ww_bytes_owned().expect("it encodes");
        let told = MessageDescriber.describe(&bytes, 0, 0).expect("it is told");
        assert_eq!(told.line, "Engine Speed 800 rpm, State Running");
        assert_eq!(told.class, AS_DESCRIBED);
    }

    #[test]
    fn a_state_without_a_name_is_its_number() {
        for (label, line, class) in [(Some("Off"), "Off", AS_DESCRIBED), (None, "3", NOT_DESCRIBED)] {
            let state = SignalStateOwned { raw: RawNumber::Unsigned(3), label: label.map(text) };
            let told = StateDescriber.describe(&state.to_ww_bytes_owned().expect("it encodes"), 0, 0).expect("it is told");
            assert_eq!((told.line.as_str(), told.class), (line, class));
        }
    }
}
