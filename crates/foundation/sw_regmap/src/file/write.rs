//! The file that holds a map. What is as when it is left out is left out.

use super::form::{CheckForm, FieldForm, Form, GroupForm, Order, RegisterForm};
use super::{FORMAT, FORMAT_VERSION, notation};
use crate::{AddressWidth, ByteOrder, ChipCheck, ChipField, ChipMap, ChipRegister, ChipValue, RegisterGroup};
use alloc::borrow::ToOwned;
use alloc::string::String;
use toml::Spanned;

/// `value` for the file, which has no places yet.
fn told<T>(value: T) -> Spanned<T> {
    Spanned::new(0..0, value)
}

/// The text `text` for the file.
fn text(text: &str) -> Spanned<String> {
    told(text.to_owned())
}

/// The text `text` for the file, left out when it is empty.
fn text_or_none(text: &str) -> Option<Spanned<String>> {
    unless(text.to_owned(), &String::new())
}

/// `value` for the file, left out when it is `preset`.
fn unless<T: PartialEq>(value: T, preset: &T) -> Option<Spanned<T>> {
    if value == *preset { None } else { Some(told(value)) }
}

impl Form {
    /// The file of `map`.
    pub(super) fn of(map: &ChipMap) -> Self {
        // most chips have one byte order, so it stands once
        let order = map.registers.first().map_or_else(ByteOrder::default, |register| register.order);
        let register_address = match map.register_address {
            AddressWidth::One => None,
            AddressWidth::Two => Some(told(2)),
        };
        let group = |group: &RegisterGroup| told(GroupForm::of(group, map.register_address));
        let register = |register: &ChipRegister| told(RegisterForm::of(register, map.register_address, order));
        Self {
            format: FORMAT.to_owned(),
            version: FORMAT_VERSION,
            id: text(&map.id),
            chip: text(&map.chip),
            description: text_or_none(&map.description),
            address: map.address.map(|address| told(notation::address_text(address.into(), AddressWidth::One))),
            register_address,
            step: map.step,
            order: order_unless(order, ByteOrder::default()),
            check: map.check.as_ref().map(|check| told(CheckForm::of(check))),
            group: map.groups.iter().map(group).collect(),
            register: map.registers.iter().map(register).collect(),
        }
    }
}

/// `order` for the file, left out when it is `preset`.
fn order_unless(order: ByteOrder, preset: ByteOrder) -> Option<Order> {
    if order == preset { None } else { Some(Order(order)) }
}

impl CheckForm {
    fn of(check: &ChipCheck) -> Self {
        let bytes = |bytes: &[u8]| text_or_none(&notation::bytes_text(bytes.iter().copied()));
        let is_masked = check.expect.iter().any(|byte| byte.mask != 0xff);
        let mask = || told(notation::bytes_text(check.expect.iter().map(|byte| byte.mask)));
        Self {
            ask: bytes(&check.ask),
            from: bytes(&check.from),
            expect: told(notation::bytes_text(check.expect.iter().map(|byte| byte.value))),
            mask: is_masked.then(mask),
        }
    }
}

impl GroupForm {
    fn of(group: &RegisterGroup, width: AddressWidth) -> Self {
        let stretches = group.stretches.iter().map(|&stretch| told(notation::stretch_text(stretch, width)));
        Self { name: text(&group.name), addresses: told(stretches.collect()) }
    }
}

impl RegisterForm {
    /// `register` of a chip whose registers send their bytes in `order`.
    fn of(register: &ChipRegister, width: AddressWidth, order: ByteOrder) -> Self {
        let scale = match &register.value {
            ChipValue::Number(scale) => Some(scale),
            ChipValue::Bits(_) => None,
        };
        Self {
            address: told(notation::address_text(register.address, width)),
            name: text(&register.name),
            width: told(register.width.bytes()),
            order: order_unless(register.order, order),
            access: register.access,
            description: text_or_none(&register.description),
            signed: scale.and_then(|scale| unless(scale.signed, &false)),
            times: scale.and_then(|scale| unless(scale.times, &1)),
            divide: scale.and_then(|scale| unless(scale.divide, &1)),
            plus: scale.and_then(|scale| unless(scale.plus, &0)),
            decimals: scale.and_then(|scale| unless(scale.decimals, &0)),
            unit: scale.and_then(|scale| text_or_none(&scale.unit)),
            field: register.fields().iter().map(|field| told(FieldForm::of(field))).collect(),
        }
    }
}

impl FieldForm {
    fn of(field: &ChipField) -> Self {
        let values = field.values.iter().map(|value| text(value)).collect();
        Self {
            bits: told(notation::bits_text(field.high, field.low)),
            name: text(&field.name),
            description: text_or_none(&field.description),
            values: if field.values.is_empty() { None } else { Some(told(values)) },
        }
    }
}
