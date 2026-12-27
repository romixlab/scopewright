//! Where in the file stands what [ChipMap::check_limits] refused: the value itself where one is to blame, else the
//! head of its register, field or group.

use super::form::{CheckForm, FieldForm, Form, GroupForm, RegisterForm};
use crate::{
    CHECK_BYTES_MAX, ChipCheck, ChipMap, DESCRIPTION_MAX, GROUPS_MAX, MapError, MapFault, MapPlace, NAME_MAX, REGISTERS_MAX, UNIT_MAX,
};
use alloc::string::String;
use core::ops::Range;
use toml::Spanned;

/// A text of the file, and the most bytes it may have.
type Limited<'f> = (&'f Spanned<String>, usize);

/// The first of `texts` that is empty or too long, as `fault` says. A text that may be empty stands after the others.
fn text_at<'f>(fault: MapFault, texts: impl IntoIterator<Item = Option<Limited<'f>>>) -> Option<Range<usize>> {
    let is_wrong = |(text, most): &Limited<'f>| match fault {
        MapFault::NoName => text.get_ref().is_empty(),
        MapFault::TooLong => text.get_ref().len() > *most,
        _ => false,
    };
    texts.into_iter().flatten().find(is_wrong).map(|(text, _most)| text.span())
}

/// The name `told` with its limit.
fn name(told: &Spanned<String>) -> Option<Limited<'_>> {
    Some((told, NAME_MAX))
}

/// The text `told`, where there is one, with the limit `most`.
fn at_most(told: Option<&Spanned<String>>, most: usize) -> Option<Limited<'_>> {
    told.map(|told| (told, most))
}

/// What `inside` finds in `told`, or else the head of it.
fn in_or_at<T>(told: &Spanned<T>, inside: impl FnOnce(&T) -> Option<Range<usize>>) -> Range<usize> {
    inside(told.get_ref()).unwrap_or_else(|| told.span())
}

impl Form {
    /// Where `error` of `map`, which the file holds, stands; `None` when it is about the whole file.
    pub(super) fn place(&self, map: &ChipMap, error: MapError) -> Option<Range<usize>> {
        let fault = error.fault;
        match error.place {
            MapPlace::Map => self.itself(fault),
            MapPlace::Check => self.in_check(map, fault),
            MapPlace::Group(at) => Some(in_or_at(self.group.get(at)?, |group| group.place(fault))),
            MapPlace::Register(at) => Some(in_or_at(self.register.get(at)?, |register| register.place(fault))),
            MapPlace::Field(register, at) => self.in_field(register, at, fault),
        }
    }

    fn in_check(&self, map: &ChipMap, fault: MapFault) -> Option<Range<usize>> {
        let (told, check) = (self.check.as_ref()?, map.check.as_ref()?);
        Some(in_or_at(told, |told| told.place(check, fault)))
    }

    fn in_field(&self, register: usize, at: usize, fault: MapFault) -> Option<Range<usize>> {
        let field = self.register.get(register)?.get_ref().field.get(at)?;
        Some(in_or_at(field, |field| field.place(fault)))
    }

    fn itself(&self, fault: MapFault) -> Option<Range<usize>> {
        match fault {
            MapFault::Address => self.address.as_ref().map(Spanned::span),
            // the first one too many
            MapFault::Count => {
                let register = self.register.get(REGISTERS_MAX).map(Spanned::span);
                register.or_else(|| self.group.get(GROUPS_MAX).map(Spanned::span))
            }
            _ => text_at(
                fault,
                [
                    name(&self.id),
                    name(&self.chip),
                    at_most(self.description.as_ref(), DESCRIPTION_MAX),
                ],
            ),
        }
    }
}

impl CheckForm {
    /// Where `fault` of `check`, which this holds, stands.
    fn place(&self, check: &ChipCheck, fault: MapFault) -> Option<Range<usize>> {
        let told = match fault {
            MapFault::Count if check.ask.len() > CHECK_BYTES_MAX => self.ask.as_ref(),
            MapFault::Count if check.from.len() > CHECK_BYTES_MAX => self.from.as_ref(),
            MapFault::Count => Some(&self.expect),
            MapFault::Bits => self.mask.as_ref(),
            _ => None,
        };
        told.map(Spanned::span)
    }
}

impl GroupForm {
    fn place(&self, fault: MapFault) -> Option<Range<usize>> {
        match fault {
            MapFault::Count => Some(self.addresses.span()),
            _ => text_at(fault, [name(&self.name)]),
        }
    }
}

impl RegisterForm {
    fn place(&self, fault: MapFault) -> Option<Range<usize>> {
        match fault {
            MapFault::SameName => Some(self.name.span()),
            MapFault::Address | MapFault::Overlap => Some(self.address.span()),
            MapFault::DivideByZero => self.divide.as_ref().map(Spanned::span),
            MapFault::Decimals => self.decimals.as_ref().map(Spanned::span),
            _ => {
                let texts = [
                    name(&self.name),
                    at_most(self.description.as_ref(), DESCRIPTION_MAX),
                    at_most(self.unit.as_ref(), UNIT_MAX),
                ];
                text_at(fault, texts)
            }
        }
    }
}

impl FieldForm {
    fn place(&self, fault: MapFault) -> Option<Range<usize>> {
        match fault {
            MapFault::Bits => Some(self.bits.span()),
            MapFault::Count => self.values.as_ref().map(Spanned::span),
            _ => {
                let values = self.values.iter().flat_map(|values| values.get_ref()).map(name);
                let description = at_most(self.description.as_ref(), DESCRIPTION_MAX);
                text_at(fault, [name(&self.name)].into_iter().chain(values).chain([description]))
            }
        }
    }
}
