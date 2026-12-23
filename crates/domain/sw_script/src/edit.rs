//! A change of a script's text.

use sw_api_types::LimitError;
use sw_script_api::{SCRIPT_TEXT_MAX, ScriptsError, TextChangeOwned};

/// `text` after `change`.
///
/// # Errors
///
/// [ScriptsError::NotOnce] when a part's old text is not there exactly once, [ScriptsError::Limit] when the result is
/// longer than a script may be.
pub fn changed(text: &str, change: &TextChangeOwned) -> Result<String, ScriptsError> {
    let parts = match change {
        TextChangeOwned::Whole(whole) => return Ok(whole.to_string()),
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
        if now.len() > SCRIPT_TEXT_MAX {
            let max = u32::try_from(SCRIPT_TEXT_MAX).unwrap_or(u32::MAX);
            return Err(ScriptsError::Limit { limit: LimitError::TooMany { max } });
        }
    }
    Ok(now)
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
        assert_eq!(changed("let a = 1;", &parts(&[("1", "2"), ("a = 2", "b = 3")])), Ok("let b = 3;".to_owned()));
    }

    #[test]
    fn a_part_that_is_not_there_once_is_refused() {
        for old in ["x", "a", ""] {
            assert_eq!(changed("a a", &parts(&[(old, "b")])), Err(ScriptsError::NotOnce), "{old:?}");
        }
    }
}
