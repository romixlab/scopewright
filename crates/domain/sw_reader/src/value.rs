//! The items of a track as values: told by the describer of their type (AI-20), else decoded with the device's API,
//! as text, fields and numbers.

use crate::PlacedItem;
use crate::bank::Signals;
use crate::numbers::{Numbers, Sampled};
use crate::uncertain::{Accuracy, declared};
use core::cmp::Ordering;
use core::fmt::Write as _;
use serde_json::Value as Json;
use std::borrow::Cow;
use std::sync::Arc;
use sw_capture::END_ESTIMATED;
use sw_describe::{Describe, Describers, Description, FieldValue};
use sw_device_capture::{DeviceSource, is_timed};
use ww_json::Codec;
use ww_quantity::{DynQuantity, DynUnit, parse_quantity};
use ww_self::{ApiBundleOwned, FieldsValueOwned, TypeLocationOwned, TypeOwned, ValueOwned};
use ww_si::units::Channel;
use ww_si::{Count, Index, Magnitude, Prefix};
use ww_tape::{ItemsOwned, TrackDefOwned, TrackKindOwned, TypeRefOwned};

/// Longest name of an item's type, in bytes: a device's API can nest names without end.
const TYPE_NAME_MAX: usize = 256;
/// The type of an item whose track tells none.
const UNTYPED: &str = "bytes";
/// The type of a change of a bank that does not decode.
const SIGNAL: &str = "signal";
/// Significant digits of the floats of a told item: as the details of a lane of the default digits write them.
pub const DIGITS: u8 = eventfull_view::series::Digits::DEFAULT.readout();

/// Turns the payloads of a track's items into values.
#[derive(Clone, Debug)]
pub struct ItemDecoder {
    pub(crate) of: ItemType,
    /// The name of the type; an enum's items are named by their variant.
    name: String,
    /// How accurate the device says its values are (TL-387).
    accuracy: Option<Accuracy>,
}

#[derive(Clone)]
pub(crate) enum ItemType {
    Told(Arc<dyn Describe>),
    Device {
        api: Arc<ApiBundleOwned>,
        ty: TypeOwned,
    },
    Numbers(Box<Numbers>),
    /// The changes of a bank of digital signals, each of the type its signal's name is.
    Signals(Signals),
    Untyped,
}

impl core::fmt::Debug for ItemType {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            ItemType::Told(describer) => f.debug_tuple("Told").field(&describer.kind()).finish(),
            ItemType::Device { ty, .. } => f.debug_struct("Device").field("ty", ty).finish_non_exhaustive(),
            ItemType::Numbers(numbers) => numbers.fmt(f),
            ItemType::Signals(_) => f.write_str("Signals"),
            ItemType::Untyped => f.write_str("Untyped"),
        }
    }
}

impl ItemDecoder {
    /// The decoder of the items of the track `def`, which a run may have kept long ago: told by the describer of their
    /// type among `describers`, else decoded with `api`, the API the run carries for the track, by way of `source`
    /// where it is a device's, else read as the numbers of a series.
    pub fn of_def(def: &TrackDefOwned, source: Option<&DeviceSource>, api: Option<&Arc<ApiBundleOwned>>, describers: &Describers) -> Self {
        if let TrackKindOwned::Levels(bank) = &def.kind {
            return Self {
                of: ItemType::Signals(Signals::of(bank)),
                name: SIGNAL.to_owned(),
                accuracy: None,
            };
        }
        let ty = match &def.items {
            ItemsOwned::ShrinkWrap(ty) => Some(ty),
            ItemsOwned::WireWeaver { item, .. } => item.as_ref(),
            _ => None,
        };
        if let Some(describer) = ty.and_then(|ty| describers.of(&ty.krate.crate_id, &ty.path)) {
            return Self::told(Arc::clone(describer));
        }
        if let Some(source) = source {
            return Self::device(source, describers);
        }
        if let Some(numbers) = Numbers::of(def) {
            return Self {
                name: numbers.name().to_owned(),
                of: ItemType::Numbers(Box::new(numbers)),
                accuracy: None,
            };
        }
        let typed = api.zip(ty).and_then(|(api, ty)| Some(Self::typed(api, defined(api, ty)?)));
        typed.unwrap_or_else(Self::untyped)
    }

    /// The decoder of items of type `ty` of `api`.
    fn typed(api: &Arc<ApiBundleOwned>, ty: TypeOwned) -> Self {
        let name = valued(api, &ty).human_name_bounded(false, api, &[], TYPE_NAME_MAX);
        Self {
            name: name.unwrap_or_else(|_| UNTYPED.to_owned()),
            of: ItemType::Device { ty, api: Arc::clone(api) },
            accuracy: None,
        }
    }

    /// The decoder of a track whose items `describer` tells: a lane of acts, a bus's I2C track (AI-20).
    pub fn told(describer: Arc<dyn Describe>) -> Self {
        let name = describer.kind().name().to_owned();
        Self { of: ItemType::Told(describer), name, accuracy: None }
    }

    /// The decoder of a track whose items have no type of their own, such as a sound file's series (FILE-2).
    pub fn untyped() -> Self {
        Self { of: ItemType::Untyped, name: UNTYPED.to_owned(), accuracy: None }
    }

    /// The decoder of the items of `source`, a stream or an observed property: told by the describer of their type among `describers`, else
    /// decoded with the device's API.
    pub fn device(source: &DeviceSource, describers: &Describers) -> Self {
        let told = source.item_type().and_then(|ty| describers.of(&ty.krate.crate_id, &ty.path).cloned());
        let of_type = || source.value_type().map_or_else(Self::untyped, |ty| Self::typed(&source.api, ty.clone()));
        Self {
            accuracy: declared(source),
            ..told.map_or_else(of_type, Self::told)
        }
    }

    /// How accurate the device of the items says their values are; `None` where it says nothing.
    #[must_use]
    pub const fn accuracy(&self) -> Option<Accuracy> {
        self.accuracy
    }

    /// The type of the items, where a describer tells them.
    pub fn kind(&self) -> Option<sw_describe::ItemKind> {
        match &self.of {
            ItemType::Told(describer) => Some(describer.kind()),
            ItemType::Device { .. } | ItemType::Numbers(_) | ItemType::Signals(_) | ItemType::Untyped => None,
        }
    }

    /// How many channels [ItemValue::channel] reads: 0 for a type without numbers, for pairs and for a grid, 1 for a
    /// value of a device, which may still be no number.
    pub fn channels(&self) -> Count<Channel, u16> {
        Count::new(match &self.of {
            ItemType::Numbers(numbers) => u16::try_from(numbers.channels()).unwrap_or(u16::MAX),
            ItemType::Device { .. } => 1,
            ItemType::Told(_) | ItemType::Signals(_) | ItemType::Untyped => 0,
        })
    }

    /// What `item` says; one that does not decode shows its bytes.
    pub fn decode<'a>(&'a self, item: &'a PlacedItem) -> ItemValue<'a> {
        self.value(&item.payload, item.flags, item.scale)
    }

    /// What the event `item` says, as [Self::decode].
    pub fn decode_numbered<'a>(&'a self, item: &'a crate::NumberedItem) -> ItemValue<'a> {
        self.value(&item.payload, item.flags, None)
    }

    fn value<'a>(&'a self, payload: &'a [u8], flags: u32, scale: Option<Magnitude>) -> ItemValue<'a> {
        let mut name = self.name.as_str();
        let decoded = match &self.of {
            ItemType::Told(describer) => describer.describe(payload, flags, DIGITS).map(|told| Decoded::Told(Box::new(told))),
            ItemType::Device { api, ty } => {
                ValueOwned::des_shrink_wrap_dyn(payload, ty, api)
                    .ok()
                    .map(|value| Decoded::Value { api, ty, value })
            }
            ItemType::Numbers(numbers) => numbers.decode(payload, scale.unwrap_or(Magnitude::ONE)).map(Decoded::Numbers),
            ItemType::Signals(signals) => signals.tell(payload).map(|(signal, told)| {
                name = signal;
                Decoded::Told(Box::new(told))
            }),
            ItemType::Untyped => None,
        };
        ItemValue { decoded: decoded.unwrap_or(Decoded::Bytes), payload, name }
    }
}

/// One number of an item.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemNumber<'a> {
    /// The number, in [Self::unit] without a prefix.
    pub number: f64,
    /// The symbol of its unit; empty for a plain number.
    pub unit: Cow<'a, str>,
}

/// One item, decoded.
#[derive(Debug)]
pub struct ItemValue<'a> {
    pub(crate) decoded: Decoded<'a>,
    payload: &'a [u8],
    name: &'a str,
}

#[derive(Debug)]
pub(crate) enum Decoded<'a> {
    Told(Box<Description>),
    Value {
        api: &'a ApiBundleOwned,
        ty: &'a TypeOwned,
        value: ValueOwned,
    },
    Numbers(Sampled<'a>),
    Bytes,
}

impl ItemValue<'_> {
    /// The name of its type: the variant of an enum, the type of the value for a stamped one, the signal of a change of a
    /// bank.
    pub fn type_name(&self) -> &str {
        match &self.decoded {
            Decoded::Value { api, ty, value } => match plain(api, ty, value).1 {
                ValueOwned::Enum { variant, .. } => variant,
                _ => self.name,
            },
            Decoded::Told(_) | Decoded::Numbers(_) | Decoded::Bytes => self.name,
        }
    }

    /// Whether it decoded; one that did not is bytes.
    pub fn is_decoded(&self) -> bool {
        !matches!(self.decoded, Decoded::Bytes | Decoded::Value { value: ValueOwned::Opaque(_), .. })
    }

    /// The item in one line: the line its describer tells, a value's text, else the type and its fields as
    /// `name=text`.
    pub fn line(&self) -> String {
        match &self.decoded {
            Decoded::Told(told) => told.line.clone(),
            Decoded::Value { api, ty, value } => {
                let (ty, value) = plain(api, ty, value);
                json(api, ty, value).map_or_else(|| hex(self.payload), |json| self.line_of(value, &json))
            }
            Decoded::Numbers(numbers) => numbers.line(),
            Decoded::Bytes => hex(self.payload),
        }
    }

    /// Its decoded fields, in order; none for one that does not decode.
    pub fn fields(&self) -> Vec<ItemField> {
        match &self.decoded {
            Decoded::Told(told) => told.fields().iter().map(|field| told_field(&field.name, &field.value)).collect(),
            Decoded::Value { api, ty, value } => json(api, ty, value).map(|json| leaves(inside(value, &json))).unwrap_or_default(),
            Decoded::Numbers(numbers) => numbers.fields(),
            Decoded::Bytes => Vec::new(),
        }
    }

    /// Its number on `channel`, 0 the first; `None` where it has none.
    pub fn channel(&self, channel: Index<Channel, u16>) -> Option<ItemNumber<'_>> {
        if let Decoded::Numbers(numbers) = &self.decoded {
            return numbers.channel(usize::from(channel.get()));
        }
        let number = self.number().filter(|_| channel.get() == 0)?;
        Some(ItemNumber { number: number.to_f64(), unit: number.symbol().into() })
    }

    /// The number it is, where it is one number and no more; `None` for one of several channels or fields.
    pub fn whole_number(&self) -> Option<ItemNumber<'_>> {
        match &self.decoded {
            Decoded::Told(told) => {
                let [field] = told.fields() else { return None };
                let (number, unit) = field.value.number().filter(|_| field.name == ItemField::WHOLE)?;
                Some(ItemNumber { number, unit: unit.into() })
            }
            Decoded::Numbers(numbers) if !numbers.is_alone() => None,
            _ => self.channel(Index::new(0)),
        }
    }

    /// Its number, with the unit of its type: a quantity, or a plain number as a ratio. `None` for anything else.
    pub(crate) fn number(&self) -> Option<DynQuantity> {
        let (api, ty, value) = match &self.decoded {
            Decoded::Value { api, ty, value } => (api, ty, value),
            Decoded::Numbers(numbers) => return numbers.number(),
            Decoded::Told(_) | Decoded::Bytes => return None,
        };
        let (ty, value) = plain(api, ty, value);
        DynQuantity::from_value(value, ty, api).or_else(|| match value {
            ValueOwned::Numeric(number) => Some(DynQuantity::new(Prefix::Unit, *number, ratio())),
            _ => None,
        })
    }

    fn line_of(&self, value: &ValueOwned, json: &Json) -> String {
        let named = matches!(value, ValueOwned::Struct { .. } | ValueOwned::Enum { .. });
        let unit = matches!(value, ValueOwned::Enum { fields: FieldsValueOwned::Unit, .. });
        if unit || !named || !(json.is_object() || json.is_array()) {
            return text_of(json);
        }
        let mut line = self.type_name().to_owned();
        for field in leaves(inside(value, json)) {
            match field.name.as_str() {
                ItemField::WHOLE => write!(line, " {}", field.text()),
                name => write!(line, " {name}={}", field.text()),
            }
            .expect("a String takes any text");
        }
        line
    }
}

/// The field `name` of a told item: a flag as one, a number without a unit as one, else its text with its unit.
fn told_field(name: &str, value: &FieldValue) -> ItemField {
    let value = match value {
        FieldValue::Flag(flag) => Json::Bool(*flag),
        FieldValue::Integer { value, unit } if unit.is_empty() => Json::from(*value),
        FieldValue::Number { value, unit } if unit.is_empty() => {
            serde_json::Number::from_f64(*value).map_or_else(|| Json::String(value.to_string()), Json::Number)
        }
        other => Json::String(other.to_string()),
    };
    ItemField { name: name.to_owned(), value }
}

/// The field `name`, a text.
fn text_field((name, text): (&str, String)) -> ItemField {
    ItemField { name: name.to_owned(), value: Json::String(text) }
}

/// One decoded field of an item.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemField {
    /// Its path in the item: "msg.type"; "value" for an item that is one value.
    pub name: String,
    value: Json,
}

/// The field that says an item's end was estimated: its device did not measure it.
pub const END_FIELD: &str = "end_estimated";
/// What [END_FIELD] says.
pub const END_ESTIMATED_TEXT: &str = "yes: the device did not measure it";

impl ItemField {
    /// The name of the field of an item that is one value.
    pub(crate) const WHOLE: &str = "value";

    pub(crate) fn new(name: String, value: Json) -> Self {
        Self { name, value }
    }

    /// The field of an item whose flags hold [END_ESTIMATED]; `None` for other flags.
    pub fn of_flags(flags: u32) -> Option<Self> {
        (flags & END_ESTIMATED != 0).then(|| text_field((END_FIELD, END_ESTIMATED_TEXT.to_owned())))
    }

    /// Its value as text: "5 ms", "true", a list as JSON.
    pub fn text(&self) -> String {
        text_of(&self.value)
    }

    /// How its size compares with that of `other`: "900 µs" is less than "1 ms". A number compares with
    /// one in hex as well: 257 is "0x101". `None` unless both are numbers, or quantities of one dimension.
    pub fn compare(&self, other: &str) -> Option<Ordering> {
        let own = parse_quantity(&self.text(), None).ok()?;
        let is_plain = own.unit == ratio();
        // text that only looks like a number, as bytes in hex, has no size
        if is_plain && self.value.is_string() {
            return None;
        }
        if let Some(other) = of_hex(other) {
            let is_number = is_plain && self.value.is_number();
            return is_number.then(|| own.to_si_f64()?.partial_cmp(&f64::from(other)))?;
        }
        sizes_compared(&own, &parse_quantity(other, None).ok()?)
    }
}

/// How the size of `one` compares with that of `other`; `None` where they are of two dimensions.
fn sizes_compared(one: &DynQuantity, other: &DynQuantity) -> Option<Ordering> {
    if one.unit.dim()? != other.unit.dim()? {
        return None;
    }
    one.to_si_f64()?.partial_cmp(&other.to_si_f64()?)
}

/// The number that `text` writes in hex: "0x101", as the line of an item shows an identifier.
fn of_hex(text: &str) -> Option<u32> {
    let digits = text.strip_prefix("0x")?;
    let is_hex = digits.bytes().all(|digit| digit.is_ascii_hexdigit());
    is_hex.then(|| u32::from_str_radix(digits, 16).ok())?
}

/// The type `ty` names, where `api` defines it. A track may name a type without its module, as those of the I2C calls
/// do: that is the type when its crate has only one of the name.
fn defined(api: &ApiBundleOwned, ty: &TypeRefOwned) -> Option<TypeOwned> {
    let its_own = |idx: u32| api.crate_version(idx).is_ok_and(|krate| krate.crate_id == ty.krate.crate_id);
    let mut bare = Vec::new();
    for location in &api.types {
        let TypeLocationOwned::InLine { ty: held, crate_idx } = location else {
            continue;
        };
        let (whole, ident) = match held {
            TypeOwned::Struct(item) => (item.is_named(&ty.path), &item.ident),
            TypeOwned::Enum(item) => (item.is_named(&ty.path), &item.ident),
            _ => continue,
        };
        if (whole || *ident == ty.path) && its_own(crate_idx.0) {
            if whole {
                return Some(held.clone());
            }
            bare.push(held);
        }
    }
    match bare.as_slice() {
        [only] => Some((*only).clone()),
        _ => None,
    }
}

/// The unit of a plain number.
pub(crate) fn ratio() -> DynUnit {
    DynUnit::from_expr(&<ww_si::units::Ratio as ww_si::exact_units::Unit>::EXPR)
}

/// The type of what the items of type `ty` say: of the value, for a stamped one.
pub(crate) fn valued<'a>(api: &'a ApiBundleOwned, ty: &'a TypeOwned) -> &'a TypeOwned {
    match ty.get_in_line(api) {
        Ok(TypeOwned::Struct(item)) if is_timed(api, item) => match &item.fields {
            ww_self::FieldsOwned::Named(fields) => fields.last().map_or(ty, |value| &value.ty),
            _ => ty,
        },
        _ => ty,
    }
}

/// `value` with its type, without the stamp of a stamped one.
pub(crate) fn plain<'a>(api: &'a ApiBundleOwned, ty: &'a TypeOwned, value: &'a ValueOwned) -> (&'a TypeOwned, &'a ValueOwned) {
    let inner = valued(api, ty);
    match value {
        ValueOwned::Struct { fields: FieldsValueOwned::Named(fields) } if !core::ptr::eq(inner, ty) => {
            fields.last().map_or((ty, value), |(_, value)| (inner, value))
        }
        _ => (ty, value),
    }
}

/// `value` as JSON, quantities as text with their unit. `None` when a part of it has no definition here.
pub(crate) fn json(api: &ApiBundleOwned, ty: &TypeOwned, value: &ValueOwned) -> Option<Json> {
    Codec::new(api).scaled().to_json(value, ty).ok()
}

/// What the fields of `value` are read from: `json`, less the variant an enum's fields are wrapped in.
fn inside<'a>(value: &ValueOwned, json: &'a Json) -> &'a Json {
    match (value, json) {
        (ValueOwned::Enum { variant, .. }, Json::Object(wrapped)) => wrapped.get(variant.as_str()).unwrap_or(json),
        _ => json,
    }
}

/// Every value in `json` that has no named parts, by its path.
fn leaves(json: &Json) -> Vec<ItemField> {
    fn walk(path: &str, json: &Json, found: &mut Vec<ItemField>) {
        match json {
            Json::Object(parts) if !parts.is_empty() => {
                for (name, part) in parts {
                    let path = if path.is_empty() { name.clone() } else { format!("{path}.{name}") };
                    walk(&path, part, found);
                }
            }
            whole => {
                let name = if path.is_empty() { ItemField::WHOLE } else { path };
                found.push(ItemField { name: name.to_owned(), value: whole.clone() });
            }
        }
    }
    let mut found = Vec::new();
    walk("", json, &mut found);
    found
}

/// `json` as text, a string without its quotes.
pub(crate) fn text_of(json: &Json) -> String {
    match json {
        Json::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// `bytes` in lowercase hex.
pub fn hex(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len().saturating_mul(2));
    for byte in bytes {
        write!(text, "{byte:02x}").expect("a String takes any text");
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn field(value: Json) -> ItemField {
        ItemField { name: ItemField::WHOLE.to_owned(), value }
    }

    #[test]
    fn numbers_and_quantities_compare_by_size() {
        for (own, other, expected) in [
            (json!(9), "10", Some(Ordering::Less)),
            (json!(257), "0x101", Some(Ordering::Equal)),
            (json!(256), "0x101", Some(Ordering::Less)),
            (json!(257), "0x", None),
            (json!("5 V"), "0x5", None),
            (json!("257"), "0x101", None),
            (json!("900 µs"), "1 ms", Some(Ordering::Less)),
            (json!("5 V"), "5000 mV", Some(Ordering::Equal)),
            (json!("5 V"), "5 A", None),
            (json!("5 V"), "5", None),
            (json!("10"), "9", None),
            (json!(true), "true", None),
            (json!("text"), "other", None),
        ] {
            assert_eq!(field(own.clone()).compare(other), expected, "{own} with {other}");
        }
    }

    #[test]
    fn fields_are_named_by_their_path() {
        let item = json!({ "msg": { "type": "Request", "data": [1, 2] }, "ok": true, "none": {} });
        let found: Vec<_> = leaves(&item).iter().map(|field| (field.name.clone(), field.text())).collect();
        let mut expected = [("msg.type", "Request"), ("msg.data", "[1,2]"), ("ok", "true"), ("none", "{}")];
        let mut found: Vec<_> = found.iter().map(|(name, text)| (name.as_str(), text.as_str())).collect();
        found.sort_unstable();
        expected.sort_unstable();
        assert_eq!(found, expected);
    }

    /// Tells a payload of one byte by its value.
    struct Bytes;

    impl Describe for Bytes {
        fn kind(&self) -> sw_describe::ItemKind {
            sw_describe::ItemKind { krate: "tests", path: "One" }
        }

        fn describe(&self, payload: &[u8], _flags: u32, _digits: u8) -> Option<Description> {
            let [byte] = payload else { return None };
            let mut told = Description::new(format!("one {byte}"), String::new(), 0);
            told.field("value", FieldValue::Integer { value: i64::from(*byte), unit: "B".into() });
            told.field("odd", FieldValue::Flag(byte % 2 == 1));
            Some(told)
        }
    }

    #[test]
    fn a_told_item_has_its_describers_line_and_fields() {
        let told = ItemDecoder::told(Arc::new(Bytes));
        let item = told.value(&[3], 0, None);
        assert_eq!((item.type_name(), item.line()), ("One", "one 3".to_owned()));
        let fields: Vec<_> = item.fields().iter().map(|field| (field.name.clone(), field.text())).collect();
        assert_eq!(fields, [("value".to_owned(), "3 B".to_owned()), ("odd".to_owned(), "true".to_owned())]);
        let fields = item.fields();
        let value = fields.first().expect("its value");
        assert_eq!(value.compare("2 B"), Some(Ordering::Greater), "a filter compares it by size");
    }

    #[test]
    fn an_item_that_does_not_decode_shows_its_bytes() {
        let told = ItemDecoder::told(Arc::new(Bytes));
        let item = told.value(&[0xff, 0x01], 0, None);
        assert_eq!((item.type_name(), item.line()), ("One", "ff01".to_owned()));
        assert!(item.fields().is_empty() && item.number().is_none(), "{item:?}");
    }
}
