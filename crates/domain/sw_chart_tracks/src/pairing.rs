//! Which message answers which, where the items do not say it.

use eventfull_chart_inputs::Message;
use std::collections::HashMap;

/// How answers find their questions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pairing {
    /// The reader matched them, or there are none.
    None,
    /// Two sides that take turns: what one says first after the other answers it. The side that speaks first asks.
    Turns,
    /// The questions of USB Power Delivery and their answers.
    UsbPd,
}

/// The questions of USB PD, each with what answers it beside [REFUSALS].
const PD_ANSWERS: &[(&str, &[&str])] = &[
    ("SourceCapabilities", &["Request"]),
    ("EprSourceCapabilities", &["EprRequest"]),
    ("Request", &["Accept"]),
    ("EprRequest", &["Accept"]),
    ("GetSourceCap", &["SourceCapabilities", "EprSourceCapabilities"]),
    ("GetSinkCap", &["SinkCapabilities", "EprSinkCapabilities"]),
    ("GetSourceCapExtended", &["SourceCapabilitiesExtended"]),
    ("GetSinkCapExtended", &["SinkCapabilitiesExtended"]),
    ("GetStatus", &["Status"]),
    ("GetPpsStatus", &["PpsStatus"]),
    ("GetSourceInfo", &["SourceInfo"]),
    ("GetRevision", &["Revision"]),
    ("GetCountryCodes", &["CountryCodes"]),
    ("GetCountryInfo", &["CountryInfo"]),
    ("GetBatteryCap", &["BatteryCapabilities"]),
    ("GetBatteryStatus", &["BatteryStatus"]),
    ("GetManufacturerInfo", &["ManufacturerInfo"]),
    ("SecurityRequest", &["SecurityResponse"]),
    ("FirmwareUpdateRequest", &["FirmwareUpdateResponse"]),
    ("DrSwap", &["Accept"]),
    ("PrSwap", &["Accept"]),
    ("VconnSwap", &["Accept"]),
    ("FrSwap", &["Accept"]),
    ("SoftReset", &["Accept"]),
    ("DataReset", &["Accept"]),
];
/// What answers any question of USB PD.
const REFUSALS: [&str; 3] = ["Reject", "Wait", "NotSupported"];

impl Pairing {
    /// Matches the answers of `messages`, which are in the order of their start.
    pub(crate) fn apply(self, messages: &mut [Message]) {
        match self {
            Self::None => {}
            Self::Turns => turns(messages),
            Self::UsbPd => by_name(messages, PD_ANSWERS),
        }
    }
}

/// The first message of the other side after one or more of the side that asks answers the last of those.
fn turns(messages: &mut [Message]) {
    let Some(asker) = messages.first().map(|first| first.from) else {
        return;
    };
    let mut open: Option<usize> = None;
    for at in 0..messages.len() {
        if messages[at].from == asker {
            open = Some(at);
        } else if let Some(asked) = open.take() {
            messages[at].answers = Some(asked);
            messages[asked].asks = true;
        }
    }
}

/// An answer goes to the latest open question of its receiver that it answers; a question asked again while it is open
/// is another try.
fn by_name(messages: &mut [Message], rules: &[(&str, &[&str])]) {
    let answers_of = |name: &str| rules.iter().find(|(ask, _)| *ask == name).map(|(_, answers)| *answers);
    let mut open: HashMap<(usize, Option<usize>), usize> = HashMap::new();
    for at in 0..messages.len() {
        let (from, to) = (messages[at].from, messages[at].to);
        let name = messages[at].name.clone();
        if let Some(asker) = to {
            let asked = open.get(&(asker, Some(from))).copied();
            let is_answer = |asked: &usize| {
                let answers = answers_of(&messages[*asked].name).unwrap_or_default();
                answers.contains(&name.as_str()) || REFUSALS.contains(&name.as_str())
            };
            if let Some(asked) = asked.filter(is_answer) {
                messages[at].answers = Some(asked);
                open.remove(&(asker, Some(from)));
            }
        }
        if answers_of(&name).is_some() {
            messages[at].asks = true;
            messages[at].repeats = open.insert((from, to), at).filter(|before| messages[*before].name == name);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eventfull_chart_inputs::ItemAt;
    use eventfull_core::{RunId, TrackId};

    fn said(ordinal: u64, from: usize, name: &str) -> Message {
        let start = ordinal as f64;
        Message {
            from,
            to: Some(1 - from),
            span: [start, start + 0.5],
            name: name.to_owned(),
            asks: false,
            answers: None,
            repeats: None,
            fault: None,
            item: ItemAt {
                run: RunId { record: [1; 16], nonce: 1 },
                track: TrackId(1),
                ordinal,
            },
        }
    }

    /// Per message what it answers, what it repeats and whether it asks.
    fn matched(messages: &[Message]) -> Vec<(Option<usize>, Option<usize>, bool)> {
        messages.iter().map(|m| (m.answers, m.repeats, m.asks)).collect()
    }

    #[test]
    fn a_power_negotiation_has_its_tries_and_answers() {
        let names = [
            (0, "SourceCapabilities"),
            (0, "SourceCapabilities"),
            (1, "Request"),
            (0, "Accept"),
            (0, "PsRdy"),
        ];
        let mut messages: Vec<Message> = (0..).zip(names).map(|(at, (from, name))| said(at, from, name)).collect();
        Pairing::UsbPd.apply(&mut messages);
        let expected = [
            (None, None, true),
            (None, Some(0), true),
            (Some(1), None, true),
            (Some(2), None, false),
            (None, None, false),
        ];
        assert_eq!(matched(&messages), expected);
    }

    #[test]
    fn a_message_that_answers_something_else_leaves_the_question_open() {
        let mut messages = vec![said(0, 0, "GetSinkCap"), said(1, 1, "Alert"), said(2, 1, "NotSupported")];
        Pairing::UsbPd.apply(&mut messages);
        assert_eq!(matched(&messages), [(None, None, true), (None, None, false), (Some(0), None, false)]);
    }

    #[test]
    fn in_turns_the_first_word_back_answers_the_last_one_said() {
        let mut messages: Vec<Message> = (0..).zip([0, 0, 1, 1, 0]).map(|(at, from)| said(at, from, "")).collect();
        Pairing::Turns.apply(&mut messages);
        let answers: Vec<Option<usize>> = messages.iter().map(|m| m.answers).collect();
        assert_eq!(answers, [None, None, Some(1), None, None]);
        assert_eq!(messages.iter().filter(|m| m.asks).count(), 1, "what nobody answered is not called a question");
    }
}
