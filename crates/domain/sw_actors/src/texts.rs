//! Texts cut or refused at the length a type of the contract holds.

use sw_api_types::SESSION_NAME_MAX;
use ww_api::prelude::MaxLen;

/// `text` as a text of at most `MAX` bytes, `None` for a longer one.
pub(crate) fn fit<const MAX: usize>(text: &str) -> Option<MaxLen<String, MAX>> {
    MaxLen::new(text.to_owned()).ok()
}

/// The name of a project, as an approval or a grant shows it.
pub(crate) fn shown_name(name: &str) -> MaxLen<String, SESSION_NAME_MAX> {
    MaxLen::new(clipped(name, SESSION_NAME_MAX)).expect("clipped to SESSION_NAME_MAX")
}

/// `text` cut at a character boundary to at most `max` bytes.
pub fn clipped(text: &str, max: usize) -> String {
    head(text, max).to_owned()
}

/// The start of `text`, at most `max` bytes, cut at a character boundary.
pub fn head(text: &str, max: usize) -> &str {
    text.get(..text.floor_char_boundary(max)).unwrap_or_default()
}
