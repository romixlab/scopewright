//! The way from the value of an item to one of its parts.

use ww_self::{FieldsValueOwned, ValueOwned};

/// A step into a value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Into the field of this name.
    Named(String),
    /// Into the field or place at this index.
    At(usize),
    /// Stays in an enum that is of this variant.
    Variant(String),
    /// Into a result that is good.
    Ok,
    /// Into a result that is an error.
    Err,
}

/// What `item` holds after `steps`, looking through each option on the way; `None` for an item without it.
pub fn held_at<'v>(steps: &[Step], item: &'v ValueOwned) -> Option<&'v ValueOwned> {
    steps.iter().try_fold(present(item)?, |value, step| present(step.down(value)?))
}

impl Step {
    /// What `value` holds one step further; `None` for one that does not hold it.
    fn down<'v>(&self, value: &'v ValueOwned) -> Option<&'v ValueOwned> {
        match (self, value) {
            (Self::Named(_) | Self::At(_), ValueOwned::Struct { fields } | ValueOwned::Enum { fields, .. }) => self.field(fields),
            (Self::At(at), ValueOwned::Tuple(items) | ValueOwned::Array(items)) => items.get(*at),
            (Self::Variant(name), ValueOwned::Enum { variant, .. }) => (variant == name).then_some(value),
            (Self::Ok, ValueOwned::Result(Ok(value))) | (Self::Err, ValueOwned::Result(Err(value))) => Some(&**value),
            _ => None,
        }
    }

    /// The field of `fields` that the step goes into.
    fn field<'v>(&self, fields: &'v FieldsValueOwned) -> Option<&'v ValueOwned> {
        match (self, fields) {
            (Self::Named(name), FieldsValueOwned::Named(fields)) => fields.iter().find(|(own, _)| own == name).map(|(_, value)| value),
            (Self::At(at), FieldsValueOwned::Unnamed(fields)) => fields.get(*at),
            _ => None,
        }
    }
}

/// `value`, or what an optional one holds.
fn present(mut value: &ValueOwned) -> Option<&ValueOwned> {
    while let ValueOwned::Option(held) = value {
        value = held.as_deref()?;
    }
    Some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_optional_part_that_is_not_there_is_none() {
        let some = ValueOwned::Option(Some(Box::new(ValueOwned::Bool(false))));
        assert_eq!(present(&some), Some(&ValueOwned::Bool(false)));
        assert_eq!(present(&ValueOwned::Option(None)), None);
    }

    #[test]
    fn a_place_of_an_array_is_gone_into() {
        let list = ValueOwned::Array(vec![ValueOwned::Bool(false), ValueOwned::Bool(true)]);
        assert_eq!(held_at(&[Step::At(1)], &list), Some(&ValueOwned::Bool(true)));
        assert_eq!(held_at(&[Step::At(2)], &list), None);
    }
}
