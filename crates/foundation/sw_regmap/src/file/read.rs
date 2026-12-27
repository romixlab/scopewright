//! The map a file holds.

use super::error::{Refused, Why};
use super::form::{CheckForm, FieldForm, Form, GroupForm, RegisterForm};
use super::{group_named_twice, notation};
use crate::{
    AddressWidth, ByteOrder, ChipCheck, ChipField, ChipMap, ChipRegister, ChipScale, ChipValue, ExpectedByte, MapError, MapFault, MapPlace,
    RegisterGroup, RegisterWidth, Text,
};
use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;
use toml::Spanned;

/// The text `told`, as a map holds it.
fn owned(told: &Spanned<String>) -> Text {
    told.get_ref().clone().into()
}

/// The text `told`, empty when it is left out.
fn owned_or_empty(told: Option<&Spanned<String>>) -> Text {
    told.map(owned).unwrap_or_default()
}

/// What `read` makes of the text `told`, or its error at that place.
fn read<T>(told: &Spanned<String>, read: impl FnOnce(&str) -> Result<T, Why>) -> Result<T, Refused> {
    read(told.get_ref()).map_err(|why| Refused::new(told, why))
}

/// The number `told`, or `preset` when it is left out.
fn number<T: Copy>(told: Option<&Spanned<T>>, preset: T) -> T {
    told.map_or(preset, |told| *told.get_ref())
}

impl Form {
    /// The map, held to its limits.
    pub(super) fn map(&self) -> Result<ChipMap, Refused> {
        let order = self.order.map_or_else(ByteOrder::default, |order| order.0);
        let map = ChipMap {
            id: owned(&self.id),
            chip: owned(&self.chip),
            description: owned_or_empty(self.description.as_ref()),
            address: self.address.as_ref().map(chip_address).transpose()?,
            register_address: self.register_address.as_ref().map_or(Ok(AddressWidth::One), address_width)?,
            step: self.step,
            check: self.check.as_ref().map(|check| check.get_ref().check()).transpose()?,
            registers: self.register.iter().map(|register| register.get_ref().register(order)).collect::<Result<_, _>>()?,
            groups: self.group.iter().enumerate().map(group).collect::<Result<_, _>>()?,
        };
        map.check_limits().map_err(|error| Refused { at: self.place(&map, error), why: Why::Map(error) })?;
        match group_named_twice(&map).and_then(|at| self.group.get(at)) {
            Some(group) => Err(Refused::new(&group.get_ref().name, Why::GroupTwice)),
            None => Ok(map),
        }
    }
}

/// The 7-bit address of a chip; the limits of the map refuse one above 0x7F.
fn chip_address(told: &Spanned<String>) -> Result<u8, Refused> {
    read(told, |text| {
        let error = MapError { place: MapPlace::Map, fault: MapFault::Address };
        u8::try_from(notation::address(text)?).map_err(|_above_a_byte| Why::Map(error))
    })
}

fn address_width(told: &Spanned<usize>) -> Result<AddressWidth, Refused> {
    match told.get_ref() {
        1 => Ok(AddressWidth::One),
        2 => Ok(AddressWidth::Two),
        _ => Err(Refused::new(told, Why::Width { most: 2 })),
    }
}

/// The group at the place `at`.
fn group((at, told): (usize, &Spanned<GroupForm>)) -> Result<RegisterGroup, Refused> {
    let told = told.get_ref();
    let stretch = |text: &Spanned<String>| {
        let (first, last) = read(text, notation::stretch)?;
        if first > last {
            let error = MapError { place: MapPlace::Group(at), fault: MapFault::Address };
            return Err(Refused::new(text, Why::Map(error)));
        }
        Ok((first, last))
    };
    Ok(RegisterGroup {
        name: owned(&told.name),
        stretches: told.addresses.get_ref().iter().map(stretch).collect::<Result<_, _>>()?,
    })
}

impl CheckForm {
    fn check(&self) -> Result<ChipCheck, Refused> {
        let bytes = |told: &Spanned<String>| read(told, notation::bytes);
        let bytes_or_none = |told: Option<&Spanned<String>>| told.map_or(Ok(Vec::new()), bytes);
        let values = bytes(&self.expect)?;
        let expect = match &self.mask {
            None => values.into_iter().map(|value| ExpectedByte { mask: 0xff, value }).collect(),
            Some(told) => {
                let masks = bytes(told)?;
                if masks.len() != values.len() {
                    return Err(Refused::new(told, Why::Mask));
                }
                masks.into_iter().zip(values).map(|(mask, value)| ExpectedByte { mask, value }).collect()
            }
        };
        Ok(ChipCheck {
            ask: bytes_or_none(self.ask.as_ref())?,
            from: bytes_or_none(self.from.as_ref())?,
            expect,
        })
    }
}

impl RegisterForm {
    /// The register; its byte order is `order` when it names none.
    fn register(&self, order: ByteOrder) -> Result<ChipRegister, Refused> {
        let width = RegisterWidth::of(*self.width.get_ref());
        Ok(ChipRegister {
            name: owned(&self.name),
            address: read(&self.address, notation::address)?,
            width: width.ok_or_else(|| Refused::new(&self.width, Why::Width { most: RegisterWidth::Four.bytes() }))?,
            order: self.order.map_or(order, |order| order.0),
            access: self.access,
            description: owned_or_empty(self.description.as_ref()),
            value: self.value()?,
        })
    }

    fn value(&self) -> Result<ChipValue, Refused> {
        if self.field.is_empty() {
            return Ok(ChipValue::Number(ChipScale {
                signed: number(self.signed.as_ref(), false),
                times: number(self.times.as_ref(), 1),
                divide: number(self.divide.as_ref(), 1),
                plus: number(self.plus.as_ref(), 0),
                decimals: number(self.decimals.as_ref(), 0),
                unit: owned_or_empty(self.unit.as_ref()),
            }));
        }
        if let Some(at) = self.of_a_number() {
            return Err(Refused { at: Some(at), why: Why::NumberAndFields });
        }
        let fields = self.field.iter().map(|field| field.get_ref().field());
        Ok(ChipValue::Bits(fields.collect::<Result<_, _>>()?))
    }

    /// Where the first key stands that only a number has.
    fn of_a_number(&self) -> Option<Range<usize>> {
        let keys = [
            self.signed.as_ref().map(Spanned::span),
            self.times.as_ref().map(Spanned::span),
            self.divide.as_ref().map(Spanned::span),
            self.plus.as_ref().map(Spanned::span),
            self.decimals.as_ref().map(Spanned::span),
            self.unit.as_ref().map(Spanned::span),
        ];
        keys.into_iter().flatten().min_by_key(|at| at.start)
    }
}

impl FieldForm {
    fn field(&self) -> Result<ChipField, Refused> {
        let (high, low) = read(&self.bits, notation::bits)?;
        let values = self.values.iter().flat_map(|values| values.get_ref());
        Ok(ChipField {
            name: owned(&self.name),
            high,
            low,
            description: owned_or_empty(self.description.as_ref()),
            values: values.map(owned).collect(),
        })
    }
}
