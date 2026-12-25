//! What the panel says of an input that another program uses and that cannot be shared (REC-13).

use super::{ANOTHER, Line, Told};
use ve_theme::Tone;

/// The programs `users` in words, and whether it is one.
pub(super) fn named(users: &[String]) -> (String, bool) {
    match users {
        [] => (ANOTHER.to_owned(), true),
        [one] => (one.clone(), true),
        [first @ .., last] => (format!("{} and {last}", first.join(", ")), false),
    }
}

/// Another program uses the input: Preview or a recording takes it over, unless that was tried and the program does not
/// let go.
pub(super) fn held(told: &Told) -> Line {
    let (who, one) = named(&told.users);
    if told.is_tried {
        let (does, there) = if one { ("does", "there") } else { ("do", "in each") };
        let text = format!("Held by {who}, which {does} not share it. Close the input {there}; this clears by itself.");
        return Line { tone: Tone::Warn, text, help: None };
    }
    let (uses, hears) = if one { ("uses", "hears") } else { ("use", "hear") };
    Line {
        tone: Tone::Neutral,
        text: format!("{who} {uses} this input. Preview or recording takes it over; {who} {hears} silence meanwhile."),
        help: None,
    }
}
