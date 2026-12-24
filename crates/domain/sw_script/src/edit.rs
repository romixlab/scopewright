//! A change of a script's text, and who changed which line.

use std::collections::{HashMap, VecDeque};
use sw_api_types::{ActorId, LimitError};
use sw_script_api::{SCRIPT_TEXT_MAX, ScriptsError, TextChangeOwned};
use ww_api::prelude::MaxLen;

/// `text` after `change`.
///
/// # Errors
///
/// [ScriptsError::NotOnce] when a part's old text is not there exactly once, [ScriptsError::Limit] when the result is
/// longer than a script may be.
pub fn changed(text: &str, change: &TextChangeOwned) -> Result<MaxLen<String, SCRIPT_TEXT_MAX>, ScriptsError> {
    let parts = match change {
        TextChangeOwned::Whole(whole) => return Ok(whole.clone()),
        // a change of a newer peer changes nothing it does not know
        TextChangeOwned::Unknown(_) => return Err(ScriptsError::NotOnce),
        TextChangeOwned::Parts(parts) => parts,
    };
    let mut now = text.to_owned();
    for part in parts.iter() {
        let old = part.old.as_str();
        let mut places = now.match_indices(old).map(|(at, _)| at);
        let (Some(at), None, false) = (places.next(), places.next(), old.is_empty()) else {
            return Err(ScriptsError::NotOnce);
        };
        drop(places);
        now.replace_range(at..at + old.len(), &part.new);
        // each step too: the parts together could make a far longer text on the way
        if now.len() > SCRIPT_TEXT_MAX {
            return Err(too_long());
        }
    }
    MaxLen::new(now).ok().ok_or_else(too_long)
}

fn too_long() -> ScriptsError {
    let max = u32::try_from(SCRIPT_TEXT_MAX).unwrap_or(u32::MAX);
    ScriptsError::Limit { limit: LimitError::TooMany { max } }
}

/// The agent behind each line of `new`, made of the text `old` with its lines' agents: a line that was there keeps its
/// own, any other is of `by`, `None` for a person.
#[must_use]
pub fn authors((old, had): (&str, &[Option<ActorId>]), new: &str, by: Option<ActorId>) -> Vec<Option<ActorId>> {
    let was: Vec<&str> = old.lines().collect();
    let now: Vec<&str> = new.lines().collect();
    let author = |line: usize| had.get(line).copied().flatten();
    let head = was.iter().zip(&now).take_while(|(a, b)| a == b).count();
    let tail = was[head..].iter().rev().zip(now[head..].iter().rev()).take_while(|(a, b)| a == b).count();
    let (was_end, now_end) = (was.len() - tail, now.len() - tail);
    let mut between: HashMap<&str, VecDeque<Option<ActorId>>> = HashMap::new();
    for (line, text) in was.iter().enumerate().take(was_end).skip(head) {
        between.entry(text).or_default().push_back(author(line));
    }
    let mut authors: Vec<_> = (0..head).map(author).collect();
    authors.extend(
        now[head..now_end]
            .iter()
            .map(|text| between.get_mut(text).and_then(VecDeque::pop_front).unwrap_or(by)),
    );
    authors.extend((was_end..was.len()).map(author));
    authors
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_script_api::TextPartOwned;
    use ww_api::prelude::MaxLen;

    fn parts(parts: &[(&str, &str)]) -> TextChangeOwned {
        let bounded = |text: &str| MaxLen::new(text.to_owned()).expect("short");
        let parts = parts.iter().map(|(old, new)| TextPartOwned { old: bounded(old), new: bounded(new) }).collect();
        TextChangeOwned::Parts(MaxLen::new(parts).expect("few"))
    }

    #[test]
    fn parts_change_in_order() {
        let now = changed("let a = 1;", &parts(&[("1", "2"), ("a = 2", "b = 3")])).expect("each part is there once");
        assert_eq!(now.as_str(), "let b = 3;", "the second part finds what the first one wrote");
    }

    #[test]
    fn a_part_that_is_not_there_once_is_refused() {
        for old in ["x", "a", ""] {
            assert_eq!(changed("a a", &parts(&[(old, "b")])), Err(ScriptsError::NotOnce), "{old:?}");
        }
    }

    #[test]
    fn a_text_never_grows_past_the_longest() {
        let long = "x".repeat(SCRIPT_TEXT_MAX);
        let refused = changed(&format!("{}a", &long[1..]), &parts(&[("a", "bcd")]));
        assert!(matches!(refused, Err(ScriptsError::Limit { .. })), "refused: {refused:?}");
    }

    #[test]
    fn a_line_keeps_who_changed_it() {
        let agent = Some(ActorId(2));
        let had = [None, agent, None, None];
        let authors = |new, by| authors(("a\nb\nc\nd", &had), new, by);
        assert_eq!(authors("a\nb\nc\nd", None), had, "nothing changed");
        assert_eq!(authors("1\nb\nc\n4", None), had, "a person's edits around it leave it marked");
        assert_eq!(authors("a\nb\nc\nc\nd", agent), [None, agent, None, agent, None], "a line said twice is new once");
        assert!(authors("", agent).is_empty(), "no line, no author");
        assert_eq!(authors("a\nb\nc\nd\ne", agent), [None, agent, None, None, agent], "a line added at the end");
    }
}
