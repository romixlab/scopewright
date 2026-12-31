//! The types of the messages, as a protobuf `FileDescriptorSet` with every type they use.
//!
//! The types of a track are proto2, where a field that is absent is told apart from one that is 0.

use crate::wire::{Value, put, put_message};

/// The labels of `FieldDescriptorProto`.
const OPTIONAL: u64 = 1;

/// The type of a field, by its number in `FieldDescriptorProto.Type`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Holds {
    Double = 1,
    Float = 2,
    Int64 = 3,
    Uint64 = 4,
    Int32 = 5,
    Fixed32 = 7,
    Bool = 8,
    Text = 9,
    Message = 11,
    Bytes = 12,
    Uint32 = 13,
    Enum = 14,
}

/// A field: its name, its number and what it holds; the full name of its type for a message or an enumeration.
#[derive(Debug, Clone)]
pub(super) struct FieldDef<'a> {
    pub(super) name: &'a str,
    pub(super) number: u32,
    pub(super) holds: Holds,
    pub(super) type_name: &'a str,
}

impl<'a> FieldDef<'a> {
    /// A field that is a number, a text or bytes.
    pub(super) const fn plain(name: &'a str, number: u32, holds: Holds) -> Self {
        Self { name, number, holds, type_name: "" }
    }
}

/// A type that is ready to be written.
#[derive(Debug, Clone)]
pub(super) struct TypeDef {
    /// Its full name.
    pub(super) name: String,
    /// The set of files that define it.
    pub(super) descriptor: Vec<u8>,
}

/// Adds the `DescriptorProto` of the message `name` as field `number`, with the enumeration `values` in it.
fn message(out: &mut Vec<u8>, name: &str, fields: &[FieldDef<'_>], values: Option<(&str, &[(&str, i64)])>) {
    put_message(out, 4, |out| {
        put(out, 1, Value::Bytes(name.as_bytes()));
        for field in fields {
            put_message(out, 2, |out| {
                put(out, 1, Value::Bytes(field.name.as_bytes()));
                put(out, 3, Value::Varint(field.number.into()));
                put(out, 4, Value::Varint(OPTIONAL));
                put(out, 5, Value::Varint(field.holds as u64));
                if !field.type_name.is_empty() {
                    put(out, 6, Value::Bytes(field.type_name.as_bytes()));
                }
            });
        }
        let Some((name, values)) = values else { return };
        put_message(out, 4, |out| {
            put(out, 1, Value::Bytes(name.as_bytes()));
            for (name, number) in values {
                put_message(out, 2, |out| {
                    put(out, 1, Value::Bytes(name.as_bytes()));
                    // a number below 0 takes the ten bytes of its 64 bits
                    put(out, 2, Value::Varint(*number as u64));
                });
            }
        });
    });
}

/// The type `scopewright.<name>` with `fields`, and the enumeration `values` in it.
pub(super) fn own(name: &str, fields: &[FieldDef<'_>], values: Option<(&str, &[(&str, i64)])>) -> TypeDef {
    let mut descriptor = Vec::new();
    put_message(&mut descriptor, 1, |out| {
        put(out, 1, Value::Bytes(format!("scopewright/{name}.proto").as_bytes()));
        put(out, 2, Value::Bytes(b"scopewright"));
        message(out, name, fields, values);
        put(out, 12, Value::Bytes(b"proto2"));
    });
    TypeDef { name: format!("scopewright.{name}"), descriptor }
}

/// The levels of `foxglove.Log`.
pub(super) const LOG_LEVELS: [(&str, i64); 6] = [
    ("UNKNOWN", 0),
    ("DEBUG", 1),
    ("INFO", 2),
    ("WARNING", 3),
    ("ERROR", 4),
    ("FATAL", 5),
];
/// The numbers of the fields of `foxglove.Log` that are written.
pub(super) const LOG_TIME: u32 = 1;
pub(super) const LOG_LEVEL: u32 = 2;
pub(super) const LOG_MESSAGE: u32 = 3;
pub(super) const LOG_NAME: u32 = 4;

/// `foxglove.Log`, as Foxglove publishes it at <https://github.com/foxglove/foxglove-sdk>, `schemas/proto/foxglove/Log.proto`.
pub(super) fn log() -> TypeDef {
    let mut descriptor = Vec::new();
    put_message(&mut descriptor, 1, |out| {
        put(out, 1, Value::Bytes(b"google/protobuf/timestamp.proto"));
        put(out, 2, Value::Bytes(b"google.protobuf"));
        let fields = [
            FieldDef::plain("seconds", 1, Holds::Int64),
            FieldDef::plain("nanos", 2, Holds::Int32),
        ];
        message(out, "Timestamp", &fields, None);
        put(out, 12, Value::Bytes(b"proto3"));
    });
    put_message(&mut descriptor, 1, |out| {
        put(out, 1, Value::Bytes(b"foxglove/Log.proto"));
        put(out, 2, Value::Bytes(b"foxglove"));
        put(out, 3, Value::Bytes(b"google/protobuf/timestamp.proto"));
        let fields = [
            FieldDef {
                name: "timestamp",
                number: LOG_TIME,
                holds: Holds::Message,
                type_name: ".google.protobuf.Timestamp",
            },
            FieldDef {
                name: "level",
                number: LOG_LEVEL,
                holds: Holds::Enum,
                type_name: ".foxglove.Log.Level",
            },
            FieldDef::plain("message", LOG_MESSAGE, Holds::Text),
            FieldDef::plain("name", LOG_NAME, Holds::Text),
            FieldDef::plain("file", 5, Holds::Text),
            FieldDef::plain("line", 6, Holds::Fixed32),
        ];
        message(out, "Log", &fields, Some(("Level", LOG_LEVELS.as_slice())));
        put(out, 12, Value::Bytes(b"proto3"));
    });
    TypeDef { name: "foxglove.Log".to_owned(), descriptor }
}
