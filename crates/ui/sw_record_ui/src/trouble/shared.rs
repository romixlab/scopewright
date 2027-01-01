//! What the panel says of a sound card the system shares among programs (REC-23): that its recordings share it, who else
//! uses it, and what the system's sound settings do to it.

use super::{Line, Told, held};
use sw_api::sw_session_api::{InputMode, InputSharingOwned, InputState};
use ve_theme::Tone;

/// What a recording shared with other programs is fit for.
const FIT: &str = "Records shared: fit for voice notes, not for measurements. The system may resample and change the samples.";

/// The lines of an input the system shares; none for another.
pub(super) fn lines(told: &Told) -> Vec<Line> {
    let is_shared = told.mode == InputMode::Shared;
    let warning = is_shared.then(|| line(Tone::Warn, FIT.to_owned()));
    let Some(sharing) = &told.sharing else {
        return warning.into_iter().collect();
    };
    let is_away = matches!(told.state, InputState::Absent | InputState::Waiting);
    // an exclusive recording goes past the system's settings
    let is_through_system = is_shared || (!told.runs && told.state == InputState::Listening);
    let settings = (is_through_system && !is_away).then(|| settings(sharing, is_shared)).flatten();
    let others = !is_shared && !told.runs && !told.is_tried && !is_away && !told.users.is_empty();
    let beside = others.then(|| {
        let (who, one) = held::named(&told.users);
        let (uses, hears) = if one { ("uses", "hears") } else { ("use", "hear") };
        line(
            Tone::Neutral,
            format!("{who} {uses} this input too. Recording takes it over; {who} {hears} silence meanwhile."),
        )
    });
    warning.into_iter().chain(settings).chain(beside).collect()
}

/// What the system's sound settings do to what is heard through it, and to a recording where that `is_shared`; `None`
/// while they do nothing.
fn settings(sharing: &InputSharingOwned, is_shared: bool) -> Option<Line> {
    if sharing.is_muted {
        let (tone, then) = if is_shared {
            (Tone::Crit, "a recording would be silent.")
        } else {
            (Tone::Warn, "Preview hears silence. An exclusive recording is not affected.")
        };
        return Some(line(tone, format!("Muted in the system's sound settings: {then}")));
    }
    let gain = sharing.gain.map(|gain| gain.get()).filter(|gain| *gain != 0)?;
    let then = if is_shared {
        "It is recorded so."
    } else {
        "An exclusive recording is not affected."
    };
    let decibels = f64::from(gain) / 10.0;
    Some(line(
        Tone::Neutral,
        format!("The system's sound settings change this level by {decibels:+.1} dB. {then}"),
    ))
}

/// A line without a button.
fn line(tone: Tone, text: String) -> Line {
    Line { tone, text, help: None }
}

#[cfg(test)]
mod tests {
    use super::super::tests::told;
    use super::*;
    use sw_api::sw_analyses_api::Db;
    use sw_api::sw_session_api::InputRate;
    use ww_api::prelude::MaxLen;

    /// An input in `state` that PipeWire shares.
    fn shareable(state: InputState) -> Told {
        let sharing = InputSharingOwned {
            engine: MaxLen::new("PipeWire".to_owned()).expect("short"),
            rate: InputRate::new(48_000_000),
            gain: Some(Db::new(0)),
            is_muted: false,
            switches_profile: false,
            is_only: false,
        };
        Told { sharing: Some(sharing), ..told(state) }
    }

    /// `told` with the system's sound settings at `gain` tenths of a decibel, or muted.
    fn set(told: Told, gain: i16, is_muted: bool) -> Told {
        let sharing = told.sharing.map(|sharing| InputSharingOwned { gain: Some(Db::new(gain)), is_muted, ..sharing });
        Told { sharing, ..told }
    }

    #[test]
    fn a_shared_recording_says_what_it_is_not_fit_for() {
        assert_eq!(lines(&shareable(InputState::Closed)), [], "an exclusive one needs no word");
        for state in [InputState::Closed, InputState::Listening, InputState::Recording, InputState::Absent] {
            let shared = Told { mode: InputMode::Shared, ..shareable(state) };
            let said = lines(&shared);
            let [line] = said.as_slice() else { panic!("one line: {said:?}") };
            assert_eq!((line.tone, line.text.as_str()), (Tone::Warn, FIT), "{state:?}");
        }
    }

    #[test]
    fn the_systems_settings_are_told_where_they_are_heard() {
        let muted = lines(&set(shareable(InputState::Listening), 0, true));
        assert_eq!(muted.first().map(|line| line.tone), Some(Tone::Warn), "only the preview is silent");
        let shared = Told {
            mode: InputMode::Shared,
            ..set(shareable(InputState::Closed), 0, true)
        };
        assert_eq!(lines(&shared).last().map(|line| line.tone), Some(Tone::Crit), "its recording would be silent");
        let down = lines(&set(shareable(InputState::Listening), -120, false));
        let text = down.first().map(|line| line.text.as_str());
        assert!(text.is_some_and(|text| text.contains("by -12.0 dB")), "{text:?}");
        let exclusive = set(shareable(InputState::Recording), -120, true);
        assert_eq!(lines(&exclusive), [], "it goes past them");
    }

    #[test]
    fn a_program_beside_is_named_before_a_recording_takes_the_card() {
        let used = |state| Told { users: vec!["Discord".to_owned()], ..shareable(state) };
        for state in [InputState::Held, InputState::Listening] {
            let said = lines(&used(state));
            let text = said.first().map(|line| line.text.as_str());
            assert!(text.is_some_and(|text| text.starts_with("Discord uses this input too.")), "{state:?}: {text:?}");
        }
        assert_eq!(lines(&used(InputState::Recording)), [], "it was taken over");
        let shared = Told { mode: InputMode::Shared, ..used(InputState::Listening) };
        assert_eq!(lines(&shared).len(), 1, "a shared recording takes nothing from it");
    }
}
