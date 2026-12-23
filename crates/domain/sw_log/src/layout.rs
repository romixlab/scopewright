//! The format strings of a firmware file, each taken apart once when the file is opened.

use crate::decode::Unread;
use defmt_parser::{DisplayHint, Fragment, ParserMode, Type};
use std::borrow::Cow;

/// The widest a number may be filled with zeros. A 128-bit number in binary takes 130 places.
const PAD_MAX: usize = 256;

/// A format string: its text in pieces, and the values a frame carries for it.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    /// Literal text and places for values, in the order they are shown.
    pub pieces: Vec<Fragment<'static>>,
    /// The type of each value, in the order they are sent.
    pub values: Vec<Type>,
}

impl Layout {
    /// The format string `text` taken apart.
    ///
    /// # Errors
    ///
    /// [`Unread::Format`] when it is none this app knows.
    pub fn of(text: &str) -> Result<Self, Unread> {
        Self::known(text).ok_or(Unread::Format)
    }

    fn known(text: &str) -> Option<Self> {
        if !are_places_dense(text) {
            return None;
        }
        let pieces = defmt_parser::parse(text, ParserMode::ForwardsCompatible).ok()?;
        let values = values(&pieces)?;
        let pieces = pieces.into_iter().map(|piece| match piece {
            Fragment::Literal(literal) => Fragment::Literal(Cow::Owned(literal.into_owned())),
            Fragment::Parameter(place) => Fragment::Parameter(place),
        });
        Some(Self { pieces: pieces.collect(), values })
    }
}

/// Whether every place numbered by hand (`{1=u8}`) names one of the values there can be.
///
/// defmt-parser makes room for as many values as the largest number says: `{4000000000}` would end the app.
fn are_places_dense(text: &str) -> bool {
    let places = text.matches('{').count();
    let mut rest = text;
    while let Some((_, place)) = rest.split_once('{') {
        if let Some(escaped) = place.strip_prefix('{') {
            rest = escaped;
            continue;
        }
        let digits = place.split(|c: char| !c.is_ascii_digit()).next().unwrap_or_default();
        if !digits.is_empty() && digits.parse::<usize>().map_or(true, |value| value >= places) {
            return false;
        }
        rest = place;
    }
    true
}

/// The types of the values for `pieces`, by their number.
fn values(pieces: &[Fragment<'_>]) -> Option<Vec<Type>> {
    let mut values: Vec<Option<Type>> = Vec::new();
    for piece in pieces {
        let Fragment::Parameter(place) = piece else { continue };
        if !is_known(&place.ty) || place.hint.as_ref().is_some_and(is_too_wide) {
            return None;
        }
        if values.len() <= place.index {
            values.resize(place.index + 1, None);
        }
        let value = values.get_mut(place.index)?;
        *value = Some(match (value.take(), &place.ty) {
            // several bit fields of one number: it is sent once, with the bits of them all
            (Some(Type::BitField(old)), Type::BitField(new)) => Type::BitField(old.start.min(new.start)..old.end.max(new.end)),
            (_, ty) => ty.clone(),
        });
    }
    values.into_iter().collect()
}

/// Whether bits, when `ty` names some, lie in the largest number there is.
fn is_known(ty: &Type) -> bool {
    match ty {
        Type::BitField(bits) => bits.start < bits.end && u32::from(bits.end) <= u128::BITS,
        _ => true,
    }
}

fn is_too_wide(hint: &DisplayHint) -> bool {
    match hint {
        DisplayHint::NoHint { zero_pad }
        | DisplayHint::Hexadecimal { zero_pad, .. }
        | DisplayHint::Octal { zero_pad, .. }
        | DisplayHint::Binary { zero_pad, .. } => *zero_pad > PAD_MAX,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::Layout;
    use defmt_parser::Type;

    fn values(text: &str) -> Option<Vec<Type>> {
        Layout::of(text).ok().map(|layout| layout.values)
    }

    #[test]
    fn values_come_in_the_order_of_their_numbers() {
        assert_eq!(values("{1=u16} {0=u8} {1=u16}"), Some(vec![Type::U8, Type::U16]));
        assert_eq!(values("{{9}} {=bool}"), Some(vec![Type::Bool]));
    }

    #[test]
    fn bit_fields_of_one_number_are_one_value() {
        assert_eq!(values("{0=0..3} {1=u8} {0=4..7}"), Some(vec![Type::BitField(0..7), Type::U8]));
    }

    #[test]
    fn a_format_string_that_asks_for_too_much_is_none() {
        assert_eq!(values("{4000000000=u8}"), None);
        assert_eq!(values("{99999999999999999999999=u8}"), None);
        assert_eq!(values("{=u8:099999999x}"), None);
        assert_eq!(values("{0=0..200}"), None);
        assert_eq!(values("{=what}"), None);
    }
}
