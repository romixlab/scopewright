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

/// A changed text, compared with the one before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Compared<'t> {
    /// The agent behind each line of the new text; `None` for a person.
    pub authors: Vec<Option<ActorId>>,
    /// The lines of the old text that are not in the new one, in their order.
    pub gone: Vec<&'t str>,
}

/// The agent behind each line of `new`, and what is gone.
///
/// `new` is made of the text `old` with its lines' agents: a line that was there keeps its own, any other is of `by`,
/// `None` for a person. What an agent takes away or moves changes what the next line does: that line is the agent's too,
/// and after a gap at the end the last one is.
#[must_use]
pub fn compared<'t>((old, had): (&'t str, &[Option<ActorId>]), new: &str, by: Option<ActorId>) -> Compared<'t> {
    let was: Vec<&str> = old.lines().collect();
    let now: Vec<&str> = new.lines().collect();
    let author = |line: usize| had.get(line).copied().flatten();
    let head = was.iter().zip(&now).take_while(|(a, b)| a == b).count();
    let tail = was[head..].iter().rev().zip(now[head..].iter().rev()).take_while(|(a, b)| a == b).count();
    let (was_end, now_end) = (was.len() - tail, now.len() - tail);
    let mut between: HashMap<&str, VecDeque<usize>> = HashMap::new();
    for (line, text) in was.iter().enumerate().take(was_end).skip(head) {
        between.entry(text).or_default().push_back(line);
    }
    // for each line past the head, the one of the old text it is
    let from = now[head..now_end].iter().map(|text| between.get_mut(text).and_then(VecDeque::pop_front));
    let from: Vec<Option<usize>> = from.chain((was_end..was.len()).map(Some)).collect();
    let mut authors: Vec<_> = (0..head).map(author).collect();
    // the old line that follows the last one, when that one is old itself
    let mut next = Some(head);
    let is_gap = |next: Option<usize>, line: usize| by.is_some() && next.is_some_and(|next| next != line);
    for line in from {
        authors.push(line.filter(|line| !is_gap(next, *line)).map_or(by, author));
        next = line.map(|line| line + 1);
    }
    if is_gap(next, was.len())
        && let Some(last) = authors.last_mut()
    {
        *last = by;
    }
    let mut left: Vec<usize> = between.into_values().flatten().collect();
    left.sort_unstable();
    Compared { authors, gone: left.into_iter().map(|line| was[line]).collect() }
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
        let authors = |new, by| compared(("a\nb\nc\nd", &had), new, by).authors;
        assert_eq!(authors("a\nb\nc\nd", None), had, "nothing changed");
        assert_eq!(authors("1\nb\nc\n4", None), had, "a person's edits around it leave it marked");
        assert_eq!(authors("a\nb\nc\nc\nd", agent), [None, agent, None, agent, None], "a line said twice is new once");
        assert!(authors("", agent).is_empty(), "no line, no author");
        assert_eq!(authors("a\nb\nc\nd\ne", agent), [None, agent, None, None, agent], "a line added at the end");
    }

    #[test]
    fn what_an_agent_takes_away_marks_the_line_after_it() {
        let agent = Some(ActorId(2));
        let after = |old: &str, new, by| compared((old, &vec![None; old.lines().count()]), new, by).authors;
        let guarded = "let a = 1;\nif ready {\nerase();\n}\nprint(a);";
        let bare = "let a = 1;\nerase();\nprint(a);";
        assert_eq!(
            after(guarded, bare, agent),
            [None, agent, agent],
            "the call without its condition, and what follows"
        );
        assert_eq!(after(guarded, bare, None), [None; 3], "a person knows what they took away");
        assert_eq!(after("a\nb\nc", "b\nc", agent), [agent, None], "the first line went");
        assert_eq!(after("a\nb\nc", "a\nb", agent), [None, agent], "the last line went");
        assert_eq!(after("a\nx\nx\nb", "a\nx\nb", agent), [None, None, agent], "one of two equal lines went");
        assert_eq!(after("a\nb\nc\nd", "a\nc\nb\nd", agent), [None, agent, agent, agent], "two lines changed places");
        assert_eq!(
            after("a\nb\nc", "a\n1\nc", agent),
            [None, agent, None],
            "a line put in the place of another one says it"
        );
    }

    #[test]
    fn the_lines_that_went_are_told_in_their_order() {
        let gone = |old: &'static str, new| compared((old, &[]), new, None).gone;
        assert_eq!(gone("a\nb\nc\nd\ne", "a\nc\n1\ne"), ["b", "d"], "one went, one was changed");
        assert_eq!(gone("a\nx\nx\nb", "a\nx\nb"), ["x"], "one of two equal lines");
        assert!(gone("a\nb\nc", "c\nb\na\nd").is_empty(), "a line that moved is still there");
    }
}
