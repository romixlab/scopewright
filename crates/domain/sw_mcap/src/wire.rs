//! Protobuf as bytes, from the encoding at <https://protobuf.dev/programming-guides/encoding>: fields written and read.

/// Bytes of the longest varint.
const VARINT_BYTES_MAX: usize = 10;

/// The value of a field as its bytes tell it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Value<'b> {
    Varint(u64),
    Fixed64(u64),
    Fixed32(u32),
    /// A text, bytes, a message, or numbers packed together.
    Bytes(&'b [u8]),
}

/// The fields of a message, one after another. It ends at the first that does not read, with `None` in its place.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Fields<'b>(pub(crate) &'b [u8]);

/// The next varint of `bytes`.
pub(crate) fn varint(bytes: &mut &[u8]) -> Option<u64> {
    let mut value = 0;
    for place in 0..VARINT_BYTES_MAX {
        let (byte, rest) = bytes.split_first()?;
        *bytes = rest;
        // the bits past 64 are dropped, as every reader does
        value |= u64::from(byte & 0x7f) << (7 * place);
        if byte & 0x80 == 0 {
            return Some(value);
        }
    }
    None
}

/// The next `N` bytes.
pub(crate) fn fixed<const N: usize>(bytes: &mut &[u8]) -> Option<[u8; N]> {
    let (value, rest) = bytes.split_first_chunk()?;
    *bytes = rest;
    Some(*value)
}

impl<'b> Fields<'b> {
    fn field(&mut self) -> Option<(u32, Value<'b>)> {
        let key = varint(&mut self.0)?;
        let number = u32::try_from(key >> 3).ok().filter(|number| *number > 0)?;
        Some((number, self.value(key & 7)?))
    }

    /// The value of a field written as `kind` says.
    fn value(&mut self, kind: u64) -> Option<Value<'b>> {
        match kind {
            0 => varint(&mut self.0).map(Value::Varint),
            1 => fixed(&mut self.0).map(|bytes| Value::Fixed64(u64::from_le_bytes(bytes))),
            2 => self.bytes().map(Value::Bytes),
            5 => fixed(&mut self.0).map(|bytes| Value::Fixed32(u32::from_le_bytes(bytes))),
            // groups, which no writer has made for many years
            _ => None,
        }
    }

    /// Bytes behind their length.
    fn bytes(&mut self) -> Option<&'b [u8]> {
        let length = usize::try_from(varint(&mut self.0)?).ok()?;
        let (value, rest) = self.0.split_at_checked(length)?;
        self.0 = rest;
        Some(value)
    }
}

impl<'b> Iterator for Fields<'b> {
    type Item = Option<(u32, Value<'b>)>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.0.is_empty() {
            return None;
        }
        let field = self.field();
        if field.is_none() {
            self.0 = &[];
        }
        Some(field)
    }
}

/// Adds `value` as a varint.
pub(crate) fn put_varint(out: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        out.push((value & 0x7f) as u8 | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

/// Adds field `number` with `value`.
pub(crate) fn put(out: &mut Vec<u8>, number: u32, value: Value<'_>) {
    let kind = match value {
        Value::Varint(_) => 0,
        Value::Fixed64(_) => 1,
        Value::Bytes(_) => 2,
        Value::Fixed32(_) => 5,
    };
    put_varint(out, u64::from(number) << 3 | kind);
    match value {
        Value::Varint(value) => put_varint(out, value),
        Value::Fixed64(value) => out.extend(value.to_le_bytes()),
        Value::Fixed32(value) => out.extend(value.to_le_bytes()),
        Value::Bytes(value) => {
            put_varint(out, value.len() as u64);
            out.extend(value);
        }
    }
}

/// Adds field `number` with the message that `fill` writes.
pub(crate) fn put_message(out: &mut Vec<u8>, number: u32, fill: impl FnOnce(&mut Vec<u8>)) {
    let mut message = Vec::new();
    fill(&mut message);
    put(out, number, Value::Bytes(&message));
}

#[cfg(test)]
mod tests {
    use super::{Fields, Value, put};

    /// The examples of the encoding's own page: 150 in field 1, "testing" in field 2.
    #[test]
    fn the_examples_of_the_specification_read_and_write() {
        let bytes = [&[0x08, 0x96, 0x01, 0x12, 0x07][..], b"testing"].concat();
        let fields: Vec<_> = Fields(&bytes).collect();
        assert_eq!(fields, [Some((1, Value::Varint(150))), Some((2, Value::Bytes(b"testing")))]);
        let mut written = Vec::new();
        for (number, value) in fields.into_iter().flatten() {
            put(&mut written, number, value);
        }
        assert_eq!(written, bytes);
    }

    #[test]
    fn a_field_that_is_cut_ends_the_message() {
        let fields: Vec<_> = Fields(&[0x08, 0x01, 0x12, 0x07, b't']).collect();
        assert_eq!(fields, [Some((1, Value::Varint(1))), None]);
        assert_eq!(Fields(&[0xff; 11]).collect::<Vec<_>>(), [None], "a varint has at most 10 bytes");
    }
}
