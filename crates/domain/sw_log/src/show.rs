//! The values of a defmt frame as text, in the way its format strings ask for.
//!
//! The text is what defmt-decoder 1.2.0 prints (`src/frame.rs`). A display hint the app does not know changes nothing,
//! as defmt's book says; that goes for `:cbor` too, whose bytes are listed.

use crate::decode::{Part, Scalar, Unread, Value};
use crate::table::{FlagsName, Table};
use defmt_parser::{DisplayHint, Fragment, Parameter, TimePrecision, Type};
use std::ops::Range;
use ww_si::prefix::One;
use ww_si::units::{Day, Hour, Minute, Second};
use ww_si::{Bytes, Rounding, Secs, Unit};

/// The longest text of one line.
const TEXT_MAX: Bytes<u32> = Bytes::new(16 << 10);

/// The text of `part`, a message or its time.
pub fn text(table: &Table, part: &Part<'_>) -> Result<String, Unread> {
    let mut shown = Shown { table, text: String::new() };
    shown.part(part, None)?;
    Ok(shown.text)
}

struct Shown<'a> {
    table: &'a Table,
    text: String,
}

/// How a value is to be shown, if anything says so.
type Hint<'h> = Option<&'h DisplayHint>;

impl Shown<'_> {
    fn push(&mut self, text: &str) -> Result<(), Unread> {
        if u32::try_from(self.text.len() + text.len()).map_or(true, |length| Bytes::new(length) > TEXT_MAX) {
            return Err(Unread::TooLarge);
        }
        self.text.push_str(text);
        Ok(())
    }

    /// `outer` is the hint of the place `part` stands in: it holds where a place in `part` has none of its own.
    fn part(&mut self, part: &Part<'_>, outer: Hint<'_>) -> Result<(), Unread> {
        for piece in &part.layout.pieces {
            match piece {
                Fragment::Literal(literal) => self.push(literal)?,
                Fragment::Parameter(place) => {
                    let value = part.values.get(place.index).ok_or(Unread::Format)?;
                    self.value(value, place, outer)?;
                }
            }
        }
        Ok(())
    }

    fn value(&mut self, value: &Value<'_>, place: &Parameter, outer: Hint<'_>) -> Result<(), Unread> {
        let hint = place.hint.as_ref().or(outer);
        match value {
            // `:?` says nothing about a number, so the hint around it does
            Value::Scalar(scalar) if hint == Some(&DisplayHint::Debug) => self.scalar(*scalar, &place.ty, outer),
            Value::Scalar(scalar) => self.scalar(*scalar, &place.ty, hint),
            Value::Text(text) if hint == Some(&DisplayHint::Debug) => self.push(&format!("{text:?}")),
            Value::Text(text) => self.push(text),
            Value::Bytes(bytes) => self.bytes(bytes, hint),
            // text all the way down, whatever a place in between says
            Value::Part(part) if outer == Some(&DisplayHint::Ascii) => self.part(part, outer),
            Value::Part(part) => self.part(part, hint),
            Value::Sequence(parts) => parts.iter().try_for_each(|part| self.part(part, hint)),
            Value::List(parts) => self.list(parts, hint),
        }
    }

    fn scalar(&mut self, scalar: Scalar, ty: &Type, hint: Hint<'_>) -> Result<(), Unread> {
        match (scalar, ty) {
            (Scalar::Bool(value), _) => self.push(&value.to_string()),
            (Scalar::Unsigned(number), Type::BitField(range)) => self.bit_field(number, range, hint),
            (Scalar::Unsigned(number), _) => self.unsigned(number, hint),
            (Scalar::Signed { number, sent }, _) => self.signed(number, sent, hint),
            (Scalar::F32(number), _) => self.push(&format!("{number:?}")),
            (Scalar::F64(number), _) => self.push(&format!("{number:?}")),
            (Scalar::Char(value), _) => self.push(value.encode_utf8(&mut [0; 4])),
        }
    }

    fn list(&mut self, parts: &[Part<'_>], hint: Hint<'_>) -> Result<(), Unread> {
        if hint == Some(&DisplayHint::Ascii) && !parts.is_empty() {
            let bytes: Option<Vec<u8>> = parts.iter().map(byte).collect();
            if let Some(bytes) = bytes {
                return self.ascii(&bytes);
            }
        }
        self.listed(parts, |shown, part| shown.part(part, hint))
    }

    /// `[a, b]`, each of `items` shown by `show`.
    fn listed<T>(&mut self, items: &[T], show: impl Fn(&mut Self, &T) -> Result<(), Unread>) -> Result<(), Unread> {
        self.push("[")?;
        for (before, item) in std::iter::once("").chain(std::iter::repeat(", ")).zip(items) {
            self.push(before)?;
            show(self, item)?;
        }
        self.push("]")
    }

    fn bytes(&mut self, bytes: &[u8], hint: Hint<'_>) -> Result<(), Unread> {
        match hint {
            Some(DisplayHint::Ascii) => self.ascii(bytes),
            Some(DisplayHint::Hexadecimal { .. } | DisplayHint::Octal { .. } | DisplayHint::Binary { .. }) => {
                self.listed(bytes, |shown, byte| shown.unsigned(u128::from(*byte), hint))
            }
            _ => self.listed(bytes, |shown, byte| shown.push(&byte.to_string())),
        }
    }

    /// `bytes` as Rust writes a byte string: `b"Hi\xff"`.
    fn ascii(&mut self, bytes: &[u8]) -> Result<(), Unread> {
        self.push("b\"")?;
        for byte in bytes {
            match byte {
                b'\'' => self.push("'")?,
                byte => self.push(&byte.escape_ascii().to_string())?,
            }
        }
        self.push("\"")
    }

    /// The bits of `number` in `range`.
    fn bit_field(&mut self, number: u128, range: &Range<u8>, hint: Hint<'_>) -> Result<(), Unread> {
        let above = u128::BITS - u32::from(range.end);
        let number = number << above >> (above + u32::from(range.start));
        match hint {
            Some(DisplayHint::Ascii) => {
                let size = usize::from(range.end - range.start).div_ceil(8);
                self.ascii(number.to_be_bytes().get(16 - size..).unwrap_or_default())
            }
            Some(DisplayHint::ISO8601(_)) => self.push(&number.to_string()),
            hint => self.unsigned(number, hint),
        }
    }

    fn unsigned(&mut self, number: u128, hint: Hint<'_>) -> Result<(), Unread> {
        let text = match hint {
            Some(DisplayHint::Seconds(precision)) => seconds(number, precision),
            Some(DisplayHint::Time(precision)) => time(number, precision)?,
            Some(DisplayHint::ISO8601(precision)) => date(number, precision)?,
            Some(DisplayHint::Bitflags { name, package, disambiguator, crate_name }) => {
                let name = FlagsName {
                    name: name.clone(),
                    package: package.clone(),
                    disambiguator: disambiguator.clone(),
                    crate_name: crate_name.clone(),
                };
                self.flags(number, &name)
            }
            Some(DisplayHint::NoHint { zero_pad }) => format!("{number:0zero_pad$}"),
            hint => radix(number, hint).unwrap_or_else(|| number.to_string()),
        };
        self.push(&text)
    }

    /// A negative number in another base than ten is shown as its bits, the way it was `sent`.
    fn signed(&mut self, number: i128, sent: u128, hint: Hint<'_>) -> Result<(), Unread> {
        let text = match hint {
            Some(DisplayHint::NoHint { zero_pad }) => format!("{number:0zero_pad$}"),
            hint => radix(sent, hint).unwrap_or_else(|| number.to_string()),
        };
        self.push(&text)
    }

    /// The names of the flags set in `number`; the number where the file does not name them.
    fn flags(&self, number: u128, name: &FlagsName) -> String {
        let Some(flags) = self.table.flags(name) else {
            return number.to_string();
        };
        let is_set = |flag: u128| number & flag == flag && (flag != 0 || number == 0);
        let set: Vec<_> = flags.filter(|(_, value)| is_set(*value)).map(|(flag, _)| flag.as_str()).collect();
        if set.is_empty() { "(empty)".to_owned() } else { set.join(" | ") }
    }
}

/// The byte `part` is, when it is nothing else.
fn byte(part: &Part<'_>) -> Option<u8> {
    match (part.layout.pieces.as_slice(), part.values.as_slice()) {
        ([Fragment::Parameter(Parameter { ty: Type::U8, .. })], [Value::Scalar(Scalar::Unsigned(byte))]) => u8::try_from(*byte).ok(),
        _ => None,
    }
}

/// `number` in the base `hint` asks for; `None` when it asks for none.
fn radix(number: u128, hint: Hint<'_>) -> Option<String> {
    let text = match *hint? {
        DisplayHint::Hexadecimal { alternate: false, uppercase: false, zero_pad } => format!("{number:0zero_pad$x}"),
        DisplayHint::Hexadecimal { alternate: false, uppercase: true, zero_pad } => format!("{number:0zero_pad$X}"),
        DisplayHint::Hexadecimal { alternate: true, uppercase: false, zero_pad } => format!("{number:#0zero_pad$x}"),
        DisplayHint::Hexadecimal { alternate: true, uppercase: true, zero_pad } => format!("{number:#0zero_pad$X}"),
        DisplayHint::Octal { alternate: false, zero_pad } => format!("{number:0zero_pad$o}"),
        DisplayHint::Octal { alternate: true, zero_pad } => format!("{number:#0zero_pad$o}"),
        DisplayHint::Binary { alternate: false, zero_pad } => format!("{number:0zero_pad$b}"),
        DisplayHint::Binary { alternate: true, zero_pad } => format!("{number:#0zero_pad$b}"),
        _ => return None,
    };
    Some(text)
}

/// `number` of the unit `precision` as whole seconds and the digits after the point, point included.
fn split(number: u128, precision: &TimePrecision) -> (u128, String) {
    match precision {
        TimePrecision::Micros => (number / 1_000_000, format!(".{:06}", number % 1_000_000)),
        TimePrecision::Millis => (number / 1_000, format!(".{:03}", number % 1_000)),
        TimePrecision::Seconds => (number, String::new()),
    }
}

fn seconds(number: u128, precision: &TimePrecision) -> String {
    let (seconds, digits) = split(number, precision);
    format!("{seconds}{digits}")
}

/// `number` as `days:hours:minutes:seconds`, without the days while there are none.
fn time(number: u128, precision: &TimePrecision) -> Result<String, Unread> {
    let (whole, digits) = split(number, precision);
    let mut rest = Secs::new(u64::try_from(whole).or(Err(Unread::Time))?);
    let days = take::<Day>(&mut rest)?;
    let (hours, minutes) = (take::<Hour>(&mut rest)?, take::<Minute>(&mut rest)?);
    let days = if days > 0 { format!("{days}:") } else { String::new() };
    Ok(format!("{days}{hours:02}:{minutes:02}:{:02}{digits}", rest.get()))
}

/// The whole units `U` in `rest`, which keeps what is left.
fn take<U: Unit>(rest: &mut Secs<u64>) -> Result<u64, Unread> {
    let whole = rest.convert_rounded::<U, One, u64>(Rounding::Truncate).ok_or(Unread::Time)?;
    let taken = whole.convert::<Second, One, u64>().ok_or(Unread::Time)?;
    *rest = rest.checked_sub(taken).ok_or(Unread::Time)?;
    Ok(whole.get())
}

/// `number` of the unit `precision` since 1970 as a date and time in UTC.
fn date(number: u128, precision: &TimePrecision) -> Result<String, Unread> {
    let (scale, format) = match precision {
        TimePrecision::Micros => (1_000, "%Y-%m-%dT%H:%M:%S%.6fZ"),
        TimePrecision::Millis => (1_000_000, "%Y-%m-%dT%H:%M:%S%.3fZ"),
        TimePrecision::Seconds => (1_000_000_000, "%Y-%m-%dT%H:%M:%SZ"),
    };
    let nanos = i128::try_from(number).ok().and_then(|number| number.checked_mul(scale)).ok_or(Unread::Time)?;
    let stamp = jiff::Timestamp::from_nanosecond(nanos).or(Err(Unread::Time))?;
    Ok(jiff::tz::TimeZone::UTC.to_datetime(stamp).strftime(format).to_string())
}
