//! Messages in protobuf, by the descriptor in the file: a `FileDescriptorSet`, as `descriptor.proto` defines it.

use super::{ELEMENTS_MAX, Fault, Leaf, Walk};
use crate::container::Schema;
use crate::wire::{Fields, Value, fixed, varint};
use std::collections::BTreeMap;

/// Most messages and enumerations of a file's schema.
const TYPES_MAX: usize = 8_192;
/// How deep a type may be defined in another.
const NESTED_MAX: usize = 32;
/// Most fields of a message type.
const FIELDS_MAX: usize = 2_048;

/// What a field holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Double,
    Float,
    /// Whole numbers as a varint, by whether they have a sign and 64 bits.
    Signed,
    Unsigned,
    ZigZag,
    Fixed32,
    Fixed64,
    SignedFixed32,
    SignedFixed64,
    Bool,
    Text,
    Bytes,
    /// The place of its type.
    Message(usize),
    Enum(usize),
    Moment,
    Lasts,
    /// Its type is not in the file, or a group.
    Unknown,
}

/// A field as the descriptor has it, before the names of types are looked up.
#[derive(Debug, Default)]
struct Raw {
    name: String,
    number: u32,
    is_repeated: bool,
    /// The number of its type in the descriptor.
    kind: u64,
    type_name: String,
    /// Whether an absent value is told: `optional` of proto3, or one of several.
    is_optional: bool,
}

#[derive(Debug)]
struct Field {
    name: String,
    number: u32,
    is_repeated: bool,
    kind: Kind,
    /// Whether the writer leaves it out where it is 0, as proto3 does.
    is_implicit: bool,
}

/// A message type.
#[derive(Debug, Default)]
struct Message {
    fields: Vec<Field>,
    /// The place of each field by its number.
    places: BTreeMap<u32, usize>,
    /// Whether it is an entry of a map: a key and a value.
    is_entry: bool,
}

/// The types of a schema.
#[derive(Debug)]
pub(crate) struct Types {
    messages: Vec<Message>,
    enums: Vec<BTreeMap<i64, String>>,
    /// The place of the type of the messages.
    root: usize,
}

/// The types while they are read.
#[derive(Debug, Default)]
struct Reading {
    /// By their full name, with whether they are of proto3: the fields, and whether each is an entry of a map.
    messages: Vec<(String, bool, Vec<Raw>, bool)>,
    enums: Vec<(String, BTreeMap<i64, String>)>,
}

/// Each field of `bytes` that reads.
fn fields(bytes: &[u8]) -> impl Iterator<Item = (u32, Value<'_>)> {
    Fields(bytes).flatten()
}

fn text(value: Value<'_>) -> String {
    match value {
        Value::Bytes(bytes) => String::from_utf8_lossy(bytes).into_owned(),
        _ => String::new(),
    }
}

/// The first field `number` of `bytes`, as a text.
fn text_of(bytes: &[u8], number: u32) -> String {
    fields(bytes).find(|(found, _)| *found == number).map_or_else(String::new, |(_, value)| text(value))
}

impl Reading {
    /// Takes a `FileDescriptorProto`.
    fn file(&mut self, file: &[u8]) {
        let package = text_of(file, 2);
        let is_proto3 = text_of(file, 12) == "proto3";
        let scope = if package.is_empty() { String::new() } else { format!(".{package}") };
        for (number, value) in fields(file) {
            match (number, value) {
                (4, Value::Bytes(message)) => self.message(message, (&scope, is_proto3), 0),
                (5, Value::Bytes(named)) => self.named(named, &scope),
                _ => {}
            }
        }
    }

    /// Takes a `DescriptorProto` in `scope`, and the types in it.
    fn message(&mut self, message: &[u8], (scope, is_proto3): (&str, bool), depth: usize) {
        if depth > NESTED_MAX || self.messages.len() >= TYPES_MAX {
            return;
        }
        let name = format!("{scope}.{}", text_of(message, 1));
        let mut raw = Vec::new();
        let mut is_entry = false;
        for (number, value) in fields(message) {
            match (number, value) {
                (2, Value::Bytes(field)) => raw.push(Raw::of(field)),
                (3, Value::Bytes(nested)) => self.message(nested, (&name, is_proto3), depth + 1),
                (4, Value::Bytes(named)) => self.named(named, &name),
                // MessageOptions, of which `map_entry` is field 7
                (7, Value::Bytes(options)) => is_entry = fields(options).any(|field| field == (7, Value::Varint(1))),
                _ => {}
            }
        }
        self.messages.push((name, is_proto3, raw, is_entry));
    }

    /// Takes an `EnumDescriptorProto` in `scope`.
    fn named(&mut self, named: &[u8], scope: &str) {
        if self.enums.len() >= TYPES_MAX {
            return;
        }
        let mut names = BTreeMap::new();
        for (number, value) in fields(named) {
            if let (2, Value::Bytes(value)) = (number, value) {
                let number = fields(value).find_map(|(number, value)| match (number, value) {
                    (2, Value::Varint(number)) => Some(number as i32),
                    _ => None,
                });
                // the first name of a number stands, as an alias comes later
                names.entry(number.unwrap_or(0).into()).or_insert_with(|| text_of(value, 1));
            }
        }
        self.enums.push((format!("{scope}.{}", text_of(named, 1)), names));
    }
}

impl Raw {
    /// Of a `FieldDescriptorProto`.
    fn of(field: &[u8]) -> Self {
        let mut raw = Self::default();
        for (number, value) in fields(field) {
            match (number, value) {
                (1, value) => raw.name = text(value),
                (3, Value::Varint(number)) => raw.number = number as u32,
                (4, Value::Varint(label)) => raw.is_repeated = label == 3,
                (5, Value::Varint(kind)) => raw.kind = kind,
                (6, value) => raw.type_name = text(value),
                // one of several, and `optional` of proto3
                (9, _) | (17, Value::Varint(1)) => raw.is_optional = true,
                _ => {}
            }
        }
        raw
    }
}

/// The places of the types by their names.
struct Places<'r> {
    messages: BTreeMap<&'r str, usize>,
    enums: BTreeMap<&'r str, usize>,
}

impl Places<'_> {
    /// What `raw` holds, by the numbers of `FieldDescriptorProto.Type`.
    fn kind(&self, raw: &Raw) -> Kind {
        match raw.kind {
            1 => Kind::Double,
            2 => Kind::Float,
            3 | 5 => Kind::Signed,
            4 | 13 => Kind::Unsigned,
            6 => Kind::Fixed64,
            7 => Kind::Fixed32,
            8 => Kind::Bool,
            9 => Kind::Text,
            12 => Kind::Bytes,
            15 => Kind::SignedFixed32,
            16 => Kind::SignedFixed64,
            17 | 18 => Kind::ZigZag,
            _ => self.named(raw),
        }
    }

    /// What `raw` holds whose type has a name.
    fn named(&self, raw: &Raw) -> Kind {
        let name = raw.type_name.as_str();
        match (raw.kind, name) {
            (11, ".google.protobuf.Timestamp") => Kind::Moment,
            (11, ".google.protobuf.Duration") => Kind::Lasts,
            (11, _) => self.messages.get(name).map_or(Kind::Unknown, |place| Kind::Message(*place)),
            (14, _) => self.enums.get(name).map_or(Kind::Signed, |place| Kind::Enum(*place)),
            _ => Kind::Unknown,
        }
    }
}

impl Types {
    /// The types that `schema` defines.
    pub(super) fn of(schema: &Schema) -> Result<Self, String> {
        let mut reading = Reading::default();
        for (number, value) in fields(&schema.data) {
            if let (1, Value::Bytes(file)) = (number, value) {
                reading.file(file);
            }
        }
        if reading.messages.iter().any(|(_, _, raw, _)| raw.len() > FIELDS_MAX) {
            return Err(format!("a type of its schema has more than {FIELDS_MAX} fields"));
        }
        let places = Places {
            messages: reading.messages.iter().enumerate().map(|(place, message)| (message.0.as_str(), place)).collect(),
            enums: reading.enums.iter().enumerate().map(|(place, named)| (named.0.as_str(), place)).collect(),
        };
        let root = places.messages.get(format!(".{}", schema.name).as_str()).copied();
        let root = root.ok_or_else(|| "its protobuf descriptor does not define its type".to_owned())?;
        let field = |raw: &Raw, is_proto3: bool| {
            let kind = places.kind(raw);
            let is_scalar = !matches!(kind, Kind::Message(_) | Kind::Moment | Kind::Lasts | Kind::Unknown);
            Field {
                name: raw.name.clone(),
                number: raw.number,
                is_repeated: raw.is_repeated,
                kind,
                is_implicit: is_proto3 && is_scalar && !raw.is_repeated && !raw.is_optional,
            }
        };
        let messages = reading.messages.iter().map(|(_, is_proto3, raw, is_entry)| Message {
            fields: raw.iter().map(|raw| field(raw, *is_proto3)).collect(),
            places: raw.iter().enumerate().map(|(place, raw)| (raw.number, place)).collect(),
            is_entry: *is_entry,
        });
        let messages = messages.collect();
        Ok(Self {
            messages,
            enums: reading.enums.into_iter().map(|(_, names)| names).collect(),
            root,
        })
    }

    pub(super) fn decode(&self, data: &[u8], walk: &mut Walk<'_>) -> Result<(), Fault> {
        self.message(self.root, data, walk)
    }

    /// Tells the fields of `data`, a message of the type at `place`.
    fn message(&self, place: usize, data: &[u8], walk: &mut Walk<'_>) -> Result<(), Fault> {
        let Some(message) = self.messages.get(place) else { return Ok(()) };
        // of each field its values, in the order of the descriptor
        let mut found: Vec<Vec<Value<'_>>> = message.fields.iter().map(|_| Vec::new()).collect();
        let mut is_whole = true;
        for field in Fields(data) {
            walk.spend()?;
            let Some((number, value)) = field else {
                is_whole = false;
                break;
            };
            if let Some(values) = message.places.get(&number).and_then(|place| found.get_mut(*place)) {
                values.push(value);
            }
        }
        for (field, values) in message.fields.iter().zip(found) {
            walk.spend()?;
            walk.at(&field.name, |walk| self.field(field, &values, walk))?;
        }
        if is_whole { Ok(()) } else { Err("a field does not read") }
    }

    /// Tells the `values` of `field`, which the path is at.
    fn field(&self, field: &Field, values: &[Value<'_>], walk: &mut Walk<'_>) -> Result<(), Fault> {
        if field.kind == Kind::Unknown {
            // told as bytes, which is all that is known of it
            if !values.is_empty() {
                walk.leaf(Leaf::Bytes(&[]));
            }
            return Ok(());
        }
        if field.is_repeated {
            return self.repeated(field, values, walk);
        }
        match values.last() {
            // the last one stands
            Some(value) => self.value(field.kind, *value, walk),
            None if field.is_implicit => self.value(field.kind, zero(field.kind), walk),
            None => Ok(()),
        }
    }

    fn repeated(&self, field: &Field, values: &[Value<'_>], walk: &mut Walk<'_>) -> Result<(), Fault> {
        let mut all = Vec::new();
        for value in values {
            match (value, field.kind) {
                (Value::Bytes(_), Kind::Text | Kind::Bytes | Kind::Message(_) | Kind::Moment | Kind::Lasts) => all.push(*value),
                (Value::Bytes(packed), kind) => unpack(packed, kind, walk, &mut all)?,
                _ => all.push(*value),
            }
        }
        if all.len() > ELEMENTS_MAX {
            walk.long(all.len());
            return Ok(());
        }
        let entry = match field.kind {
            Kind::Message(place) => self.messages.get(place).filter(|message| message.is_entry),
            _ => None,
        };
        for (index, value) in all.into_iter().enumerate() {
            match (entry, value) {
                (Some(entry), Value::Bytes(data)) => self.entry(entry, data, walk)?,
                _ => walk.at_index(index, |walk| self.value(field.kind, value, walk))?,
            }
        }
        Ok(())
    }

    /// Tells the value of the entry `data` of a map, at its key.
    fn entry(&self, entry: &Message, data: &[u8], walk: &mut Walk<'_>) -> Result<(), Fault> {
        let find = |number: u32| fields(data).filter(|field| field.0 == number).last().map(|field| field.1);
        let kind = |number: u32| entry.fields.iter().find(|field| field.number == number).map_or(Kind::Unknown, |field| field.kind);
        let key = match find(1) {
            Some(Value::Bytes(key)) => String::from_utf8_lossy(key).into_owned(),
            Some(Value::Varint(key)) => key.to_string(),
            Some(Value::Fixed64(key)) => key.to_string(),
            Some(Value::Fixed32(key)) => key.to_string(),
            None if kind(1) == Kind::Text => String::new(),
            None => "0".to_owned(),
        };
        let value = find(2).unwrap_or_else(|| zero(kind(2)));
        walk.at(&key, |walk| self.value(kind(2), value, walk))
    }

    /// Tells `value`, which is of `kind`.
    fn value(&self, kind: Kind, value: Value<'_>, walk: &mut Walk<'_>) -> Result<(), Fault> {
        walk.spend()?;
        match (kind, value) {
            (Kind::Message(place), Value::Bytes(data)) => return walk.deeper(|walk| self.message(place, data, walk)),
            (Kind::Enum(place), Value::Varint(number)) => {
                let number = number as i64;
                let name = self.enums.get(place).and_then(|names| names.get(&number));
                walk.leaf(Leaf::Named(number, name.map(String::as_str)));
            }
            (Kind::Moment, Value::Bytes(_)) => walk.leaf(Leaf::Moment),
            (Kind::Lasts, Value::Bytes(data)) => walk.leaf(Leaf::Lasts(seconds(data))),
            (Kind::Text, Value::Bytes(text)) => walk.leaf(Leaf::Text(str::from_utf8(text).or(Err("a text is no UTF-8"))?)),
            (Kind::Bytes, Value::Bytes(bytes)) => walk.leaf(Leaf::Bytes(bytes)),
            _ => walk.leaf(number(kind, value).ok_or("a field is not of the kind its descriptor says")?),
        }
        Ok(())
    }
}

/// Adds the numbers of `kind` that are `packed` together to `all`.
fn unpack<'b>(mut packed: &'b [u8], kind: Kind, walk: &mut Walk<'_>, all: &mut Vec<Value<'b>>) -> Result<(), Fault> {
    while !packed.is_empty() {
        walk.spend()?;
        let value = match kind {
            Kind::Double | Kind::Fixed64 | Kind::SignedFixed64 => fixed(&mut packed).map(|bytes| Value::Fixed64(u64::from_le_bytes(bytes))),
            Kind::Float | Kind::Fixed32 | Kind::SignedFixed32 => fixed(&mut packed).map(|bytes| Value::Fixed32(u32::from_le_bytes(bytes))),
            _ => varint(&mut packed).map(Value::Varint),
        };
        all.push(value.ok_or("a list of numbers is cut")?);
    }
    Ok(())
}

/// The value of `kind` that a writer leaves out.
const fn zero(kind: Kind) -> Value<'static> {
    match kind {
        Kind::Double | Kind::Fixed64 | Kind::SignedFixed64 => Value::Fixed64(0),
        Kind::Float | Kind::Fixed32 | Kind::SignedFixed32 => Value::Fixed32(0),
        Kind::Text | Kind::Bytes | Kind::Message(_) | Kind::Moment | Kind::Lasts | Kind::Unknown => Value::Bytes(&[]),
        _ => Value::Varint(0),
    }
}

/// `value` as the number of `kind` it is; none where it is another.
fn number(kind: Kind, value: Value<'_>) -> Option<Leaf<'static>> {
    Some(match (kind, value) {
        (Kind::Double, Value::Fixed64(bits)) => Leaf::Number(f64::from_bits(bits)),
        (Kind::Float, Value::Fixed32(bits)) => Leaf::Number(f32::from_bits(bits).into()),
        (Kind::Signed, Value::Varint(bits)) => Leaf::Whole((bits as i64).into()),
        (Kind::Unsigned, Value::Varint(bits)) => Leaf::Whole(bits.into()),
        (Kind::ZigZag, Value::Varint(bits)) => Leaf::Whole(((bits >> 1) as i64 ^ -((bits & 1) as i64)).into()),
        (Kind::Fixed64, Value::Fixed64(bits)) => Leaf::Whole(bits.into()),
        (Kind::SignedFixed64, Value::Fixed64(bits)) => Leaf::Whole((bits as i64).into()),
        (Kind::Fixed32, Value::Fixed32(bits)) => Leaf::Whole(bits.into()),
        (Kind::SignedFixed32, Value::Fixed32(bits)) => Leaf::Whole((bits as i32).into()),
        (Kind::Bool, Value::Varint(bits)) => Leaf::Flag(bits != 0),
        _ => return None,
    })
}

/// A `google.protobuf.Duration` in seconds.
fn seconds(data: &[u8]) -> f64 {
    let part = |wanted: u32| {
        let found = fields(data).find_map(|field| match field {
            (number, Value::Varint(bits)) if number == wanted => Some(bits as i64),
            _ => None,
        });
        found.unwrap_or(0) as f64
    };
    part(1) + part(2) / 1e9
}

#[cfg(test)]
mod tests {
    use crate::container::Schema;
    use crate::decode::Decoder;
    use crate::decode::seen::seen;
    use crate::wire::{Value, put, put_message};

    /// A field of a descriptor: its name, number, label, type and the name of that.
    fn field(out: &mut Vec<u8>, (name, number, label, kind): (&str, u64, u64, u64), type_name: &str) {
        put_message(out, 2, |out| {
            put(out, 1, Value::Bytes(name.as_bytes()));
            put(out, 3, Value::Varint(number));
            put(out, 4, Value::Varint(label));
            put(out, 5, Value::Varint(kind));
            if !type_name.is_empty() {
                put(out, 6, Value::Bytes(type_name.as_bytes()));
            }
        });
    }

    /// `t.M` of proto3: a double, a packed list of zigzag numbers, an enumeration, and a map from texts to `t.M`.
    fn schema() -> Schema {
        let mut set = Vec::new();
        put_message(&mut set, 1, |file| {
            put(file, 2, Value::Bytes(b"t"));
            put_message(file, 4, |message| {
                put(message, 1, Value::Bytes(b"M"));
                field(message, ("x", 1, 1, 1), "");
                field(message, ("list", 2, 3, 18), "");
                field(message, ("mode", 3, 1, 14), ".t.Mode");
                field(message, ("parts", 4, 3, 11), ".t.M.PartsEntry");
                put_message(message, 3, |entry| {
                    put(entry, 1, Value::Bytes(b"PartsEntry"));
                    field(entry, ("key", 1, 1, 9), "");
                    field(entry, ("value", 2, 1, 5), "");
                    put_message(entry, 7, |options| put(options, 7, Value::Varint(1)));
                });
            });
            put_message(file, 5, |named| {
                put(named, 1, Value::Bytes(b"Mode"));
                put_message(named, 2, |value| {
                    put(value, 1, Value::Bytes(b"IDLE"));
                    put(value, 2, Value::Varint(0));
                });
            });
            put(file, 12, Value::Bytes(b"proto3"));
        });
        Schema {
            name: "t.M".to_owned(),
            encoding: "protobuf".to_owned(),
            data: set,
        }
    }

    #[test]
    fn fields_read_by_the_descriptor_and_zeros_left_out_are_told() {
        let decoder = Decoder::of(Some(&schema()), "protobuf").expect("a decoder");
        let mut data = Vec::new();
        put(&mut data, 2, Value::Bytes(&[1, 4]));
        put_message(&mut data, 4, |entry| {
            put(entry, 1, Value::Bytes(b"left"));
            put(entry, 2, Value::Varint(7));
        });
        // a field no descriptor names
        put(&mut data, 99, Value::Varint(7));
        let expected = [
            "x Number(0.0)",
            "list[0] Whole(-1)",
            "list[1] Whole(2)",
            "mode Named(0, Some(\"IDLE\"))",
            "parts.left Whole(7)",
        ];
        assert_eq!(seen(&decoder, &data), (expected.map(str::to_owned).to_vec(), true));
    }

    #[test]
    fn a_cut_message_and_a_schema_without_its_type_are_told() {
        let decoder = Decoder::of(Some(&schema()), "protobuf").expect("a decoder");
        assert!(!seen(&decoder, &[0x09, 0, 0]).1);
        let other = Schema { name: "t.Other".to_owned(), ..schema() };
        assert!(Decoder::of(Some(&other), "protobuf").is_err());
        assert!(Decoder::of(None, "protobuf").is_err());
    }
}
