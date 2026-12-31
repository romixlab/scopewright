//! What an item holds at a part.

use crate::number;
use crate::part::{Kind, Part};
use std::sync::Arc;
use sw_reader::held_at;
use ww_self::{ApiBundleOwned, ValueOwned};

/// Longest word of a lane, in bytes; the card over the item has the rest.
pub const WORD_BYTES_MAX: usize = 128;
/// What an error is called that has no text and no name.
const ERROR: &str = "error";

impl Part {
    /// What `item` holds at this part; `None` for an item without it.
    pub(crate) fn held<'v>(&self, item: &'v ValueOwned) -> Option<&'v ValueOwned> {
        held_at(&self.steps, item)
    }

    /// The number of `item` at this part, a part of a type of `bundle`; `None`, never zero, for an item without it.
    pub fn number(&self, item: &ValueOwned, bundle: &ApiBundleOwned) -> Option<f64> {
        number::number(self.held(item)?, &self.ty, bundle)
    }

    /// The word of `item` at this part: a variant's name, `true` or `false`, a text, what an error says. `None` for an
    /// item without it.
    pub fn word(&self, item: &ValueOwned) -> Option<Arc<str>> {
        let held = self.held(item)?;
        let word = match held {
            ValueOwned::Enum { variant, .. } => clipped(variant),
            ValueOwned::Bool(true) => "true",
            ValueOwned::Bool(false) => "false",
            ValueOwned::String(text) => clipped(text),
            ValueOwned::Char(own) => return Some(own.to_string().into()),
            ValueOwned::Numeric(number) if self.kind == Kind::Errors => return Some(number.to_f64().to_string().into()),
            _ if self.kind == Kind::Errors => ERROR,
            _ => return None,
        };
        Some(word.into())
    }
}

/// As much of `text` as a lane keeps.
fn clipped(text: &str) -> &str {
    text.get(..text.floor_char_boundary(WORD_BYTES_MAX)).unwrap_or(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Split;
    use eventfull_view::decode::GraphFields;
    use sw_own_types_testkit::{Drive, Mode, Status, api, status_type};

    fn split() -> Split {
        Split::of(api(), &status_type(), &GraphFields::default())
    }

    #[track_caller]
    fn word(item: &Status, path: &str) -> Option<String> {
        let split = split();
        split.part(path).expect("a part").word(&item.value()).map(|word| word.to_string())
    }

    #[track_caller]
    fn number(item: &Status, path: &str) -> Option<f64> {
        let split = split();
        split.part(path).expect("a part").number(&item.value(), api())
    }

    #[test]
    fn an_enum_and_a_bool_say_their_names() {
        let item = Status { on: true, mode: Mode::Run, ..Status::default() };
        assert_eq!(word(&item, "on").as_deref(), Some("true"));
        assert_eq!(word(&item, "mode").as_deref(), Some("Run"));
        assert_eq!(word(&item, "drive").as_deref(), Some("Off"));
    }

    #[test]
    fn the_fields_of_another_variant_are_no_data() {
        let speed = Status {
            drive: Drive::Speed { rpm: 900, note: "warm".to_owned() },
            ..Status::default()
        };
        assert_eq!((number(&speed, "drive.Speed.rpm"), number(&speed, "drive.Hold")), (Some(900.0), None));
        assert_eq!(word(&speed, "drive.Speed.note").as_deref(), Some("warm"));
        let hold = Status { drive: Drive::Hold(3), ..Status::default() };
        assert_eq!((number(&hold, "drive.Speed.rpm"), number(&hold, "drive.Hold")), (None, Some(3.0)));
        assert_eq!(word(&hold, "drive.Speed.note"), None);
    }

    #[test]
    fn an_option_without_a_value_and_an_error_are_no_number() {
        let none = Status { last: Err(()), ..Status::default() };
        assert_eq!((number(&none, "limit"), number(&none, "last")), (None, None));
        assert_eq!(word(&none, "last.Err").as_deref(), Some("Hot"));
        let some = Status { limit: Some(5), last: Ok(6), ..Status::default() };
        assert_eq!((number(&some, "limit"), number(&some, "last")), (Some(5.0), Some(6.0)));
        assert_eq!(word(&some, "last.Err"), None);
    }

    #[test]
    fn a_place_of_an_array_and_a_nested_field_are_read() {
        let item = Status { cells: [1, 2, 3], deep: (7, true), ..Status::default() };
        assert_eq!(number(&item, "cells.2"), Some(3.0));
        assert_eq!(number(&item, "outer.inner.level"), Some(7.0));
        assert_eq!(word(&item, "outer.inner.closed").as_deref(), Some("true"));
    }

    #[test]
    fn a_long_text_is_cut_at_a_letter() {
        let text = "ä".repeat(WORD_BYTES_MAX);
        assert_eq!(clipped(&text).len(), WORD_BYTES_MAX);
        assert_eq!(clipped("short"), "short");
    }
}
