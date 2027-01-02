//! What the panel says of a recording that did not go on though its device is back (TL-4).

use super::{Button, Line, STOP_WAITING, STOP_WAITING_TIP, Told, minutes};
use crate::model::Ask;
use sw_api::sw_session_api::WhenBack;
use ve_theme::Tone;

/// The button that tries again.
pub(super) const RECORD_ON: &str = "Record on";
/// Why it is off while that runs.
const TRYING: &str = "It is being tried again now";

/// The line that says when it stopped and why, with the button that tries again; `None` for a recording that is not stuck.
pub(super) fn line(told: &Told) -> Option<Line> {
    let stuck = told.stuck.as_ref()?;
    let at = told
        .recording
        .as_ref()
        .map(|recording| format!(" at {}", minutes(recording.length)))
        .unwrap_or_default();
    let why = stuck.why.as_str().trim_end_matches('.');
    Some(Line {
        tone: Tone::Crit,
        text: format!("Stopped{at}: {why}. Everything up to there is saved."),
        help: Some(Button {
            label: RECORD_ON.to_owned(),
            tip: format!("Tries again to go on recording {}, onto the same tracks", told.name),
            asks: Ask::RecordOn(told.source.clone()),
            off: stuck.is_trying.then_some(TRYING),
        }),
    })
}

/// What such a recording still waits for, with the button that ends the wait.
pub(super) fn waits(told: &Told) -> Line {
    Line {
        tone: Tone::Neutral,
        text: "It also goes on by itself once the device is connected anew.".to_owned(),
        help: Some(Button {
            label: STOP_WAITING.to_owned(),
            tip: STOP_WAITING_TIP.to_owned(),
            asks: Ask::WhenBack(told.source.clone(), WhenBack::Wait),
            off: None,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{recording, told};
    use super::super::{Told, common};
    use super::*;
    use sw_api::sw_api_types::SessionTime;
    use sw_api::sw_session_api::{InputState, InputStuckOwned};
    use ww_api::prelude::MaxLen;
    use ww_si::Nanos;

    /// A recording of 187 s whose device is back and did not open.
    fn stuck(is_trying: bool) -> Told {
        let stuck = InputStuckOwned {
            at: SessionTime::new(Nanos::new(0)),
            why: MaxLen::new("pw0 is back, but rx did not open in 5 tries: off".to_owned()).expect("short"),
            is_trying,
        };
        Told {
            recording: Some(recording(187, 0, 0)),
            stuck: Some(stuck),
            ..told(InputState::Waiting)
        }
    }

    #[test]
    fn a_recording_that_did_not_go_on_says_when_and_why_and_is_tried_again() {
        let told = stuck(false);
        let lines = common(&told);
        let [stopped, waits] = lines.as_slice() else {
            panic!("two lines: {lines:?}")
        };
        assert_eq!(
            stopped.text,
            "Stopped at 3:07: pw0 is back, but rx did not open in 5 tries: off. Everything up to there is saved."
        );
        assert_eq!(stopped.tone, Tone::Crit);
        let help = stopped.help.as_ref().expect("a button");
        assert_eq!((help.label.as_str(), &help.asks, help.off), (RECORD_ON, &Ask::RecordOn(told.source.clone()), None));
        assert!(!waits.text.contains("Unplugged"), "its device is there: {}", waits.text);
        assert_eq!(waits.help.as_ref().map(|help| help.label.as_str()), Some(STOP_WAITING));
    }

    #[test]
    fn the_button_is_off_while_it_is_tried() {
        let lines = common(&stuck(true));
        let help = lines.first().and_then(|line| line.help.as_ref()).expect("a button");
        assert_eq!(help.off, Some(TRYING));
    }
}
