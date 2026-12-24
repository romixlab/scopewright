//! Functions over whole runs of bytes, which a script calls instead of looping over them.
//!
//! A script and a device give every argument here, so each place and each width is checked and nothing panics.

use core::fmt;
use std::sync::LazyLock;

/// The end of a SLIP frame.
const SLIP_END: u8 = 0xC0;
/// The start of an escape in a SLIP frame.
const SLIP_ESC: u8 = 0xDB;
/// After [SLIP_ESC]: a [SLIP_END] of the data.
const SLIP_ESC_END: u8 = 0xDC;
/// After [SLIP_ESC]: a [SLIP_ESC] of the data.
const SLIP_ESC_ESC: u8 = 0xDD;

/// Widest field [field] reads: its value fits a script's integer without a sign.
const FIELD_MAX: u32 = 63;

/// Why a function over bytes gave no answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BytesError {
    /// `len` bytes at `at` are not all inside data of `of` bytes.
    Outside {
        /// The first byte asked for.
        at: i64,
        /// How many bytes are read there.
        len: usize,
        /// The length of the data.
        of: usize,
    },
    /// The bits asked for are not all inside the data.
    BitsOutside {
        /// The byte the bits are counted from.
        at: i64,
        /// The first bit, from the lowest of that byte.
        from: i64,
        /// How many bits.
        width: i64,
        /// The length of the data in bytes.
        of: usize,
    },
    /// A field has 1 to 63 bits.
    FieldWidth(i64),
    /// The number is no byte.
    NotAByte(i64),
    /// No bytes can be cut off: the length is negative.
    Negative(i64),
    /// The text holds a character that is no hexadecimal digit.
    NotHex {
        /// The character.
        found: char,
        /// Its place in the text.
        at: usize,
    },
    /// The last byte of a hexadecimal text has one digit.
    HalfAByte,
    /// The first line alone is longer than a text may be. It stays in the buffer.
    LineTooLong {
        /// The longest text.
        max: usize,
    },
    /// A CRC has 1 to 32 bits.
    CrcWidth(i64),
    /// A value of a CRC does not fit its width.
    CrcValue {
        /// Which one: `poly`, `init` or `xor_out`.
        name: &'static str,
        /// The width of the CRC in bits.
        width: u32,
    },
}

impl fmt::Display for BytesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Outside { at, len, of } => write!(f, "{len} bytes at {at} are outside the data, which has {of} bytes"),
            Self::BitsOutside { at, from, width, of } => {
                write!(f, "{width} bits from bit {from} at {at} are outside the data, which has {of} bytes")
            }
            Self::FieldWidth(width) => write!(f, "a field has 1 to {FIELD_MAX} bits, not {width}"),
            Self::NotAByte(number) => write!(f, "{number} is no byte: a byte is 0 to 255"),
            Self::Negative(length) => write!(f, "a length is not negative: {length}"),
            Self::NotHex { found, at } => write!(f, "{found:?} at {at} is no hexadecimal digit"),
            Self::HalfAByte => f.write_str("the last byte has one hexadecimal digit, not two"),
            Self::LineTooLong { max } => {
                write!(f, "a line is longer than {max} bytes, the longest text; `take_until(10)` cuts it off as bytes")
            }
            Self::CrcWidth(width) => write!(f, "a CRC has 1 to 32 bits, not {width}"),
            Self::CrcValue { name, width } => write!(f, "`{name}` does not fit a CRC of {width} bits"),
        }
    }
}

impl core::error::Error for BytesError {}

/// `number` as a byte.
pub fn byte(number: i64) -> Result<u8, BytesError> {
    u8::try_from(number).or(Err(BytesError::NotAByte(number)))
}

/// Takes the whole lines off the front of `rest`, without their `\n` or `\r\n`, and leaves the unfinished one there.
///
/// It takes at most `lines_max` lines with at most `text_max` bytes together. The lines after those stay in `rest` for
/// the next call.
///
/// # Errors
///
/// [BytesError::LineTooLong] when the first line alone is longer than `text_max`; `rest` stays as it is.
pub fn take_lines(rest: &mut Vec<u8>, lines_max: usize, text_max: usize) -> Result<Vec<String>, BytesError> {
    let mut lines = Vec::new();
    let mut taken = 0;
    let mut room = text_max;
    for whole in rest.split_inclusive(|byte| *byte == b'\n') {
        let Some(line) = whole.strip_suffix(b"\n") else { break };
        if lines.len() >= lines_max {
            break;
        }
        let line = text(line.strip_suffix(b"\r").unwrap_or(line));
        let Some(left) = room.checked_sub(line.len()) else {
            if lines.is_empty() {
                return Err(BytesError::LineTooLong { max: text_max });
            }
            break;
        };
        room = left;
        taken += whole.len();
        lines.push(line);
    }
    rest.drain(..taken);
    Ok(lines)
}

/// Takes `length` bytes off the front of `rest`; `None`, and nothing is taken, when there are fewer.
pub fn take(rest: &mut Vec<u8>, length: i64) -> Result<Option<Vec<u8>>, BytesError> {
    if length < 0 {
        return Err(BytesError::Negative(length));
    }
    let end = usize::try_from(length).ok().filter(|end| *end <= rest.len());
    Ok(end.map(|end| rest.drain(..end).collect()))
}

/// Takes the front of `rest` up to and with the first `last`; `None`, and nothing is taken, when it is not there.
pub fn take_until(rest: &mut Vec<u8>, last: u8) -> Option<Vec<u8>> {
    let at = rest.iter().position(|byte| *byte == last)?;
    Some(rest.drain(..=at).collect())
}

/// The place of the first `wanted` in `data` at `from` or after it. An empty `wanted` is at `from`.
///
/// It looks at each byte of both once, up to the end of the place found, whatever they hold.
pub fn find(data: &[u8], wanted: &[u8], from: i64) -> Result<Option<usize>, BytesError> {
    let outside = BytesError::Outside { at: from, len: wanted.len(), of: data.len() };
    if from < 0 {
        return Err(outside);
    }
    let Some((start, tail)) = usize::try_from(from).ok().and_then(|start| Some((start, data.get(start..)?))) else {
        return Ok(None);
    };
    if wanted.is_empty() {
        return Ok(Some(start));
    }
    if wanted.len() > tail.len() {
        return Ok(None);
    }
    // for each front of `wanted`, the longest shorter front that it ends with (Knuth, Morris and Pratt)
    let mut fronts = vec![0];
    let mut held = 0;
    for byte in wanted.iter().skip(1) {
        held = held_with(wanted, &fronts, held, *byte);
        fronts.push(held);
    }
    held = 0;
    for (at, byte) in tail.iter().enumerate() {
        held = held_with(wanted, &fronts, held, *byte);
        if held == wanted.len() {
            return Ok(Some(start + at + 1 - held));
        }
    }
    Ok(None)
}

/// How many bytes of the front of `wanted` the data ends with after `byte`, when it ended with `held` of them before.
fn held_with(wanted: &[u8], fronts: &[usize], mut held: usize, byte: u8) -> usize {
    while wanted.get(held) != Some(&byte) {
        let Some(shorter) = held.checked_sub(1).and_then(|last| fronts.get(last)) else {
            return 0;
        };
        held = *shorter;
    }
    held + 1
}

/// The `N` bytes of `data` at `at`, for a number made of them.
pub fn array<const N: usize>(data: &[u8], at: i64) -> Result<[u8; N], BytesError> {
    let found = usize::try_from(at).ok().and_then(|at| data.get(at..)?.first_chunk::<N>());
    found.copied().ok_or(BytesError::Outside { at, len: N, of: data.len() })
}

/// The `width` bits from bit `from` of the byte at `at`, as a number without a sign.
///
/// Bit 0 is the lowest of that byte. The field goes on in the bytes after it, whose bits are higher: the order of a
/// little-endian number.
pub fn field(data: &[u8], at: i64, from: i64, width: i64) -> Result<i64, BytesError> {
    let outside = || BytesError::BitsOutside { at, from, width, of: data.len() };
    let wide = u32::try_from(width).ok().filter(|wide| (1..=FIELD_MAX).contains(wide));
    let wide = wide.ok_or(BytesError::FieldWidth(width))?;
    let at_byte = usize::try_from(at).ok();
    let from_bit = usize::try_from(from).ok();
    let (Some(at_byte), Some(from_bit)) = (at_byte, from_bit) else {
        return Err(outside());
    };
    let first = at_byte.checked_add(from_bit / 8).ok_or_else(outside)?;
    let skipped = (from_bit % 8) as u32;
    let length = (skipped + wide).div_ceil(8) as usize;
    let end = first.checked_add(length).ok_or_else(outside)?;
    let held = data.get(first..end).ok_or_else(outside)?;
    // at most 7 + 63 bits, so a u128 holds them
    let whole = held.iter().rev().fold(0_u128, |whole, byte| (whole << 8) | u128::from(*byte));
    let mask = (1_u128 << wide) - 1;
    Ok(((whole >> skipped) & mask) as i64)
}

/// All of `bytes` combined with exclusive or: the checksum of a GPS sentence.
#[must_use]
pub fn xor(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0, |sum, byte| sum ^ byte)
}

/// The sum of `data`, its lowest 8 bits.
#[must_use]
pub fn sum8(data: &[u8]) -> u8 {
    data.iter().fold(0, |sum, byte| sum.wrapping_add(*byte))
}

/// CRC-8/SMBUS: polynomial 0x07 from 0.
#[must_use]
pub fn crc8(data: &[u8]) -> u32 {
    static TABLE: LazyLock<Table> = LazyLock::new(|| Table::new(Crc { width: 8, poly: 0x07, init: 0, reflect: false, xor_out: 0 }));
    TABLE.checksum(data)
}

/// CRC-16/MODBUS: polynomial 0x8005 from 0xFFFF, reflected.
#[must_use]
pub fn crc16_modbus(data: &[u8]) -> u32 {
    static TABLE: LazyLock<Table> = LazyLock::new(|| Table::new(Crc { width: 16, poly: 0x8005, init: 0xFFFF, reflect: true, xor_out: 0 }));
    TABLE.checksum(data)
}

/// The CRC-16 mostly named CCITT (CRC-16/IBM-3740, "CCITT-FALSE"): polynomial 0x1021 from 0xFFFF.
#[must_use]
pub fn crc16_ccitt(data: &[u8]) -> u32 {
    static TABLE: LazyLock<Table> = LazyLock::new(|| {
        Table::new(Crc {
            width: 16,
            poly: 0x1021,
            init: 0xFFFF,
            reflect: false,
            xor_out: 0,
        })
    });
    TABLE.checksum(data)
}

/// CRC-32 of zip, PNG and Ethernet: polynomial 0x04C11DB7 from all ones, reflected and inverted.
#[must_use]
pub fn crc32(data: &[u8]) -> u32 {
    static TABLE: LazyLock<Table> = LazyLock::new(|| {
        Table::new(Crc {
            width: 32,
            poly: 0x04C1_1DB7,
            init: u32::MAX,
            reflect: true,
            xor_out: u32::MAX,
        })
    });
    TABLE.checksum(data)
}

/// A CRC of 1 to 32 bits, as catalogues give it: the polynomial without its highest bit, not reflected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Crc {
    /// 1 to 32.
    width: u32,
    poly: u32,
    init: u32,
    /// Whether the bits of each byte and of the result go lowest first.
    reflect: bool,
    xor_out: u32,
}

impl Crc {
    /// A CRC of `width` bits.
    ///
    /// # Errors
    ///
    /// [BytesError::CrcWidth] for a width that is not 1 to 32, [BytesError::CrcValue] for a value that does not fit it.
    pub fn new(width: i64, poly: i64, init: i64, reflect: bool, xor_out: i64) -> Result<Self, BytesError> {
        let wide = u32::try_from(width).ok().filter(|wide| (1..=u32::BITS).contains(wide));
        let width = wide.ok_or(BytesError::CrcWidth(width))?;
        let fits = |name, value: i64| {
            let value = u32::try_from(value).ok().filter(|value| u64::from(*value) < 1_u64 << width);
            value.ok_or(BytesError::CrcValue { name, width })
        };
        Ok(Self {
            width,
            poly: fits("poly", poly)?,
            init: fits("init", init)?,
            reflect,
            xor_out: fits("xor_out", xor_out)?,
        })
    }

    /// The CRC of `data`, computed bit by bit: no table is made for it.
    #[must_use]
    pub fn checksum(self, data: &[u8]) -> u32 {
        self.over(data, |byte| self.entry(byte))
    }

    /// The CRC of `data`, where `entry` answers what [Self::entry] does.
    fn over(self, data: &[u8], entry: impl Fn(u8) -> u32) -> u32 {
        // a reflected register holds its bits at the low end, the other at the high end
        let unused = u32::BITS - self.width;
        if self.reflect {
            let init = self.init.reverse_bits() >> unused;
            let end = data.iter().fold(init, |held, byte| (held >> 8) ^ entry(held as u8 ^ byte));
            end ^ self.xor_out
        } else {
            let init = self.init << unused;
            let end = data.iter().fold(init, |held, byte| (held << 8) ^ entry((held >> 24) as u8 ^ byte));
            (end >> unused) ^ self.xor_out
        }
    }

    /// What `byte` adds to the register as it leaves it.
    fn entry(self, byte: u8) -> u32 {
        let unused = u32::BITS - self.width;
        if self.reflect {
            let poly = self.poly.reverse_bits() >> unused;
            (0..8).fold(u32::from(byte), |held, _| (held >> 1) ^ if held & 1 == 1 { poly } else { 0 })
        } else {
            let poly = self.poly << unused;
            (0..8).fold(u32::from(byte) << 24, |held, _| (held << 1) ^ if held >> 31 == 1 { poly } else { 0 })
        }
    }
}

/// A CRC with what each byte adds, computed once.
struct Table {
    crc: Crc,
    entries: [u32; 256],
}

impl Table {
    fn new(crc: Crc) -> Self {
        let mut entries = [0; 256];
        for (byte, entry) in (0..=u8::MAX).zip(&mut entries) {
            *entry = crc.entry(byte);
        }
        Self { crc, entries }
    }

    fn checksum(&self, data: &[u8]) -> u32 {
        // every byte has its entry
        self.crc.over(data, |byte| self.entries.get(usize::from(byte)).copied().unwrap_or_default())
    }
}

/// The data of a COBS frame, with or without the zero that ends it; `None` when the frame is broken.
#[must_use]
pub fn cobs_decode(frame: &[u8]) -> Option<Vec<u8>> {
    let mut left = frame.strip_suffix(&[0]).unwrap_or(frame);
    if left.is_empty() || left.contains(&0) {
        return None;
    }
    let mut data = Vec::with_capacity(left.len());
    while let Some((code, tail)) = left.split_first() {
        let (block, after) = tail.split_at_checked(usize::from(*code).checked_sub(1)?)?;
        data.extend_from_slice(block);
        // a full block stands for no zero, and neither does the last one
        if *code != u8::MAX && !after.is_empty() {
            data.push(0);
        }
        left = after;
    }
    Some(data)
}

/// The data of a SLIP frame, with or without the ends around it; `None` when the frame is broken.
#[must_use]
pub fn slip_decode(frame: &[u8]) -> Option<Vec<u8>> {
    let start = frame.iter().position(|byte| *byte != SLIP_END).unwrap_or(frame.len());
    let end = frame.iter().rposition(|byte| *byte != SLIP_END).map_or(start, |last| last + 1);
    let inner = frame.get(start..end)?;
    let mut data = Vec::with_capacity(inner.len());
    let mut left = inner.iter();
    while let Some(byte) = left.next() {
        data.push(match *byte {
            SLIP_END => return None,
            SLIP_ESC => match *left.next()? {
                SLIP_ESC_END => SLIP_END,
                SLIP_ESC_ESC => SLIP_ESC,
                _ => return None,
            },
            byte => byte,
        });
    }
    Some(data)
}

/// `data` as hexadecimal digits, two for each byte, in small letters without spaces.
#[must_use]
pub fn hex(data: &[u8]) -> String {
    let digits = data.iter().flat_map(|byte| [byte >> 4, byte & 0xF]);
    digits.filter_map(|digit| char::from_digit(u32::from(digit), 16)).collect()
}

/// The bytes `text` writes as hexadecimal digits, two for each. Spaces and line ends between them are skipped.
///
/// # Errors
///
/// [BytesError::NotHex] for any other character, [BytesError::HalfAByte] for an odd number of digits.
pub fn from_hex(text: &str) -> Result<Vec<u8>, BytesError> {
    let mut data = Vec::with_capacity(text.len() / 2);
    let mut high = None;
    for (at, found) in text.chars().enumerate() {
        if found.is_ascii_whitespace() {
            continue;
        }
        let digit = found.to_digit(16).ok_or(BytesError::NotHex { found, at })? as u8;
        match high.take() {
            Some(high) => data.push((high << 4) | digit),
            None => high = Some(digit),
        }
    }
    if high.is_some() { Err(BytesError::HalfAByte) } else { Ok(data) }
}

/// `data` as UTF-8 text; a byte that is none is shown as `\xNN`.
#[must_use]
pub fn text(data: &[u8]) -> String {
    let mut text = String::with_capacity(data.len());
    for chunk in data.utf8_chunks() {
        text.push_str(chunk.valid());
        for byte in chunk.invalid() {
            text.push_str("\\x");
            text.push_str(&hex(&[*byte]));
        }
    }
    text
}

#[cfg(test)]
mod tests;
