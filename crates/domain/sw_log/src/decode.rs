//! The values of a defmt frame, read with the table of the firmware.
//!
//! A frame comes from outside. Every length it gives is checked against the bytes that are left, and both the depth and
//! the number of its values have a limit, so a broken frame is an error and no more.
//!
//! The encoding is what defmt 1.2.0 writes (`src/export/mod.rs`, `defmt-macros` `src/function_like/log/codegen.rs`).

use crate::layout::Layout;
use crate::lines::Level;
use crate::table::{Entry, FormatIndex, Table};
use defmt_parser::Type;
use std::ops::Range;
use ww_si::Count;
use ww_si::units::Item;

/// How deep types may lie in each other.
const DEPTH_MAX: u8 = 32;

/// The most types one frame may hold. A type without values takes no bytes, so the bytes alone set no limit.
const PARTS_MAX: Count<Item, u16> = Count::new(4096);

/// Why a frame could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unread {
    /// It ends before its values do.
    Cut,
    /// Its index is none of a message.
    Unknown,
    /// A format string in it is none this app knows.
    Format,
    /// A value in it is none of its type.
    Broken,
    /// It holds too many values, too deep, or its text is too long.
    TooLarge,
    /// A number to show as a date is none.
    Time,
}

impl Unread {
    /// The reason in words, for the line of the frame.
    pub fn why(self) -> &'static str {
        match self {
            Self::Cut => "the frame is cut",
            Self::Unknown => "the firmware file does not know this frame",
            Self::Format => "the app does not know its format string",
            Self::Broken => "a value in the frame is broken",
            Self::TooLarge => "the frame is too large to show",
            Self::Time => "a time in the frame is out of range",
        }
    }
}

/// One value of a frame.
#[derive(Debug, Clone, PartialEq)]
pub enum Value<'a> {
    Scalar(Scalar),
    Text(&'a str),
    Bytes(&'a [u8]),
    Part(Part<'a>),
    /// What a type wrote itself, piece by piece.
    Sequence(Vec<Part<'a>>),
    List(Vec<Part<'a>>),
}

/// A value that holds no other.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Scalar {
    Bool(bool),
    Unsigned(u128),
    /// `sent` is the number as its bytes hold it, without a sign.
    Signed {
        number: i128,
        sent: u128,
    },
    F32(f32),
    F64(f64),
    Char(char),
}

/// A format string with its values.
#[derive(Debug, Clone, PartialEq)]
pub struct Part<'a> {
    pub layout: &'a Layout,
    pub values: Vec<Value<'a>>,
}

/// A frame.
#[derive(Debug)]
pub struct Frame<'a> {
    pub time: Option<Part<'a>>,
    pub level: Option<Level>,
    pub message: Part<'a>,
}

/// The frame `bytes` start with, and the bytes after it.
pub fn frame<'a>(table: &'a Table, bytes: &'a [u8]) -> Result<(Frame<'a>, &'a [u8]), Unread> {
    let mut reader = Reader { table, rest: bytes, parts: Count::new(0) };
    let Some(Entry::Message(level, message)) = table.entry(reader.format()?) else {
        return Err(Unread::Unknown);
    };
    let time = match table.time() {
        Some(time) => Some(reader.part(time, 0)?),
        None => None,
    };
    let message = reader.part(message, 0)?;
    Ok((Frame { time, level: *level, message }, reader.rest))
}

struct Reader<'a> {
    table: &'a Table,
    /// The bytes that are left.
    rest: &'a [u8],
    /// How many types were read.
    parts: Count<Item, u16>,
}

impl<'a> Reader<'a> {
    fn take(&mut self, length: usize) -> Result<&'a [u8], Unread> {
        let (taken, rest) = self.rest.split_at_checked(length).ok_or(Unread::Cut)?;
        self.rest = rest;
        Ok(taken)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], Unread> {
        let (taken, rest) = self.rest.split_first_chunk().ok_or(Unread::Cut)?;
        self.rest = rest;
        Ok(*taken)
    }

    /// An unsigned number of `size` bytes, at most 16, the lowest first.
    fn unsigned(&mut self, size: usize) -> Result<u128, Unread> {
        let bytes = self.take(size)?;
        Ok(bytes.iter().rev().fold(0, |number, byte| number << 8 | u128::from(*byte)))
    }

    /// A length, always sent in four bytes.
    fn length(&mut self) -> Result<usize, Unread> {
        usize::try_from(u32::from_le_bytes(self.array()?)).or(Err(Unread::Cut))
    }

    fn format(&mut self) -> Result<FormatIndex, Unread> {
        Ok(FormatIndex::new(u16::from_le_bytes(self.array()?)))
    }

    /// The values of `layout`, which lies in `depth` others.
    fn part(&mut self, layout: &'a Result<Layout, Unread>, depth: u8) -> Result<Part<'a>, Unread> {
        let layout = layout.as_ref().map_err(|unread| *unread)?;
        self.parts = Count::new(self.parts.get() + 1);
        if depth > DEPTH_MAX || self.parts > PARTS_MAX {
            return Err(Unread::TooLarge);
        }
        let values = layout.values.iter().map(|ty| self.value(ty, depth)).collect::<Result<_, _>>()?;
        Ok(Part { layout, values })
    }

    fn value(&mut self, ty: &Type, depth: u8) -> Result<Value<'a>, Unread> {
        match ty {
            Type::Str | Type::IStr | Type::Debug | Type::Display => self.text(ty).map(Value::Text),
            Type::U8Slice => {
                let length = self.length()?;
                self.take(length).map(Value::Bytes)
            }
            Type::U8Array(length) => self.take(*length).map(Value::Bytes),
            Type::Format | Type::FormatSequence | Type::FormatSlice | Type::FormatArray(_) => self.nested(ty, depth + 1),
            scalar => self.scalar(scalar).map(Value::Scalar),
        }
    }

    fn scalar(&mut self, ty: &Type) -> Result<Scalar, Unread> {
        match ty {
            Type::Bool => self.bool().map(Scalar::Bool),
            Type::F32 => Ok(Scalar::F32(f32::from_le_bytes(self.array()?))),
            Type::F64 => Ok(Scalar::F64(f64::from_le_bytes(self.array()?))),
            Type::Char => char::from_u32(u32::from_le_bytes(self.array()?)).map(Scalar::Char).ok_or(Unread::Broken),
            Type::BitField(range) => self.bit_field(range).map(Scalar::Unsigned),
            number => self.number(number),
        }
    }

    /// One byte, which is 0 or 1.
    fn bool(&mut self) -> Result<bool, Unread> {
        match self.array()? {
            [0] => Ok(false),
            [1] => Ok(true),
            _ => Err(Unread::Broken),
        }
    }

    fn number(&mut self, ty: &Type) -> Result<Scalar, Unread> {
        let size = match ty {
            Type::U8 | Type::I8 => 1,
            Type::U16 | Type::I16 => 2,
            // the size of a pointer is always sent as four bytes
            Type::U32 | Type::I32 | Type::Usize | Type::Isize => 4,
            Type::U64 | Type::I64 => 8,
            Type::U128 | Type::I128 => 16,
            _ => return Err(Unread::Format),
        };
        let sent = self.unsigned(size)?;
        if !matches!(ty, Type::I8 | Type::I16 | Type::I32 | Type::I64 | Type::I128 | Type::Isize) {
            return Ok(Scalar::Unsigned(sent));
        }
        // the sign moves to the top and back, which copies it into every bit above the number
        let above = (size_of::<u128>() - size) * 8;
        Ok(Scalar::Signed { number: (sent << above).cast_signed() >> above, sent })
    }

    /// The number whose bits in `range` are asked for, sent without the bytes below and above them.
    fn bit_field(&mut self, range: &Range<u8>) -> Result<u128, Unread> {
        let lowest = range.start / 8;
        let used = range.end.div_ceil(8) - lowest;
        Ok(self.unsigned(used.next_power_of_two().into())? << (u32::from(lowest) * 8))
    }

    fn text(&mut self, ty: &Type) -> Result<&'a str, Unread> {
        let bytes = match ty {
            Type::IStr => {
                let Some(Entry::Text(text)) = self.table.entry(self.format()?) else {
                    return Err(Unread::Broken);
                };
                return Ok(text);
            }
            Type::Str => {
                let length = self.length()?;
                self.take(length)?
            }
            // the text of `Debug` or `Display`: a byte that UTF-8 never holds ends it
            _ => {
                let end = self.rest.iter().position(|byte| *byte == 0xff).ok_or(Unread::Cut)?;
                let text = self.take(end)?;
                self.take(1)?;
                text
            }
        };
        std::str::from_utf8(bytes).or(Err(Unread::Broken))
    }

    fn nested(&mut self, ty: &Type, depth: u8) -> Result<Value<'a>, Unread> {
        match ty {
            Type::FormatSequence => self.sequence(depth).map(Value::Sequence),
            Type::FormatSlice => {
                let length = self.length()?;
                self.list(length, depth)
            }
            Type::FormatArray(length) => self.list(*length, depth),
            _ => {
                let format = self.format()?;
                self.variant(format, depth).map(Value::Part)
            }
        }
    }

    /// What a type wrote itself, up to the index zero.
    fn sequence(&mut self, depth: u8) -> Result<Vec<Part<'a>>, Unread> {
        let mut parts = Vec::new();
        loop {
            let format = self.format()?;
            if format.get() == 0 {
                return Ok(parts);
            }
            parts.push(self.variant(format, depth)?);
        }
    }

    /// `length` values of one type. No room is made for them before they are read: the length is only a claim.
    fn list(&mut self, length: usize, depth: u8) -> Result<Value<'a>, Unread> {
        let format = self.format()?;
        let parts = (0..length).map(|_| self.variant(format, depth)).collect::<Result<_, _>>()?;
        Ok(Value::List(parts))
    }

    /// A value of the type `format`. An enum says first which of its variants it is, when it has more than one.
    fn variant(&mut self, format: FormatIndex, depth: u8) -> Result<Part<'a>, Unread> {
        let Some(Entry::Part(variants)) = self.table.entry(format) else {
            return Err(Unread::Broken);
        };
        let variant = match variants.len() {
            0 | 1 => 0,
            2..=0xff => self.unsigned(1)?,
            0x100..=0xffff => self.unsigned(2)?,
            _ => self.unsigned(4)?,
        };
        let layout = usize::try_from(variant).ok().and_then(|variant| variants.get(variant)).ok_or(Unread::Broken)?;
        self.part(layout, depth)
    }
}
