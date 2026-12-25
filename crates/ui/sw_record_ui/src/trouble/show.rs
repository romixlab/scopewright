//! What the panel says of an input it has no level of, because other programs use it or may use it (REC-13).

use super::{ANOTHER, Button, Does, Line, Taking, Told};
use ve_theme::Tone;

/// The button that shows the level of an input that other programs may use, which takes it from them.
pub(super) const SHOW_LEVEL: &str = "Show level";
/// Why an input nobody asked for has no level, and what Show level does.
const UNHEARD: &str = "No level yet. Show level takes the card from other programs while it is shown.";
/// What Show level does with an input no program is known to use.
const UNHEARD_TIP: &str = "Opens the card for its level, and connects it first where it is not. It is let go while this panel \
                           is hidden and once the card is disconnected. Recording needs no level.";
/// Nobody asked for the level of an input that listening takes from other programs: it shows after a click.
pub(super) fn unheard() -> Line {
    Line {
        tone: Tone::Neutral,
        text: UNHEARD.to_owned(),
        help: Some(Button {
            label: SHOW_LEVEL.to_owned(),
            tip: UNHEARD_TIP.to_owned(),
            does: Does::TakeOver,
        }),
    }
}

/// Another program uses the input: it is taken over on a click, unless that was tried and the program does not let go.
pub(super) fn held(told: &Told) -> Line {
    let (who, one) = match told.users.as_slice() {
        [] => (ANOTHER.to_owned(), true),
        [one] => (one.clone(), true),
        [first @ .., last] => (format!("{} and {last}", first.join(", ")), false),
    };
    if told.taking == Taking::Tried {
        let (does, there) = if one { ("does", "there") } else { ("do", "in each") };
        let text = format!("Held by {who}, which {does} not share it. Close the input {there}; this clears by itself.");
        return Line { tone: Tone::Warn, text, help: None };
    }
    let (uses, hears) = if one { ("uses", "hears") } else { ("use", "hear") };
    let gets = if one { "gets" } else { "get" };
    Line {
        tone: Tone::Neutral,
        text: format!("{who} {uses} this input. Measuring or recording takes it over; {who} {hears} silence meanwhile."),
        // asked for already: the next reading tells how it went
        help: (told.taking == Taking::No).then(|| Button {
            label: SHOW_LEVEL.to_owned(),
            tip: format!("Takes the input from {who} and shows the level. {who} {gets} it back when this panel is hidden or closed."),
            does: Does::TakeOver,
        }),
    }
}
