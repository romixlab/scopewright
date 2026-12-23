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
    let found = tail.windows(wanted.len()).position(|window| window == wanted);
    Ok(found.map(|at| start + at))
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
    let (Some(at_byte), Some(from_bit)) = (at_byte, from_bit) else { return Err(outside()) };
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
    static TABLE: LazyLock<Table> =
        LazyLock::new(|| Table::new(Crc { width: 16, poly: 0x8005, init: 0xFFFF, reflect: true, xor_out: 0 }));
    TABLE.checksum(data)
}

/// The CRC-16 mostly named CCITT (CRC-16/IBM-3740, "CCITT-FALSE"): polynomial 0x1021 from 0xFFFF.
#[must_use]
pub fn crc16_ccitt(data: &[u8]) -> u32 {
    static TABLE: LazyLock<Table> =
        LazyLock::new(|| Table::new(Crc { width: 16, poly: 0x1021, init: 0xFFFF, reflect: false, xor_out: 0 }));
    TABLE.checksum(data)
}

/// CRC-32 of zip, PNG and Ethernet: polynomial 0x04C11DB7 from all ones, reflected and inverted.
#[must_use]
pub fn crc32(data: &[u8]) -> u32 {
    static TABLE: LazyLock<Table> = LazyLock::new(|| {
        Table::new(Crc { width: 32, poly: 0x04C1_1DB7, init: u32::MAX, reflect: true, xor_out: u32::MAX })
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
mod tests {
    use super::*;

    /// What every catalogue gives the check value of a CRC for.
    const CHECK: &[u8] = b"123456789";
    /// No limit a test meets.
    const FREE: usize = usize::MAX;

    /// Numbers that look random and are the same in every run (xorshift).
    struct Numbers(u64);

    impl Numbers {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }

        /// One below `end`, which is not 0.
        fn below(&mut self, end: usize) -> usize {
            (self.next() % end as u64) as usize
        }

        /// Up to 40 bytes, most of them ones the functions look for.
        fn data(&mut self) -> Vec<u8> {
            const LIKELY: [u8; 10] = [0, b'\n', b'\r', b'a', SLIP_END, SLIP_ESC, SLIP_ESC_END, SLIP_ESC_ESC, 2, 0xFF];
            let length = self.below(41);
            (0..length)
                .map(|_| {
                    let any = self.next() as u8;
                    LIKELY.get(self.below(14)).copied().unwrap_or(any)
                })
                .collect()
        }

        /// A number near an edge, or any.
        fn integer(&mut self) -> i64 {
            const EDGES: [i64; 14] = [i64::MIN, i64::MIN + 1, -1, 0, 1, 7, 8, 32, 33, 63, 64, 255, 256, i64::MAX];
            let any = self.next() as i64;
            EDGES.get(self.below(18)).copied().unwrap_or(any)
        }
    }

    fn lines(rest: &mut Vec<u8>) -> Vec<String> {
        take_lines(rest, FREE, FREE).expect("no line is too long")
    }

    #[test]
    fn whole_lines_are_taken_and_the_rest_stays() {
        let mut rest = b"one\r\ntwo\n\nend".to_vec();
        assert_eq!(lines(&mut rest), ["one", "two", ""], "both line ends are cut off");
        assert_eq!(rest, b"end", "the unfinished line stays");
        assert!(lines(&mut rest).is_empty(), "no whole line");
    }

    #[test]
    fn a_line_split_over_three_chunks_comes_whole() {
        let mut rest = Vec::new();
        let taken: Vec<_> = [b"$GP".as_slice(), b"GLL,1\r", b"\nnext"]
            .into_iter()
            .map(|chunk| {
                rest.extend_from_slice(chunk);
                lines(&mut rest)
            })
            .collect();
        assert_eq!(taken, [vec![], vec![], vec!["$GPGLL,1".to_owned()]], "it comes with its line end");
        assert_eq!(rest, b"next", "what follows stays");
    }

    #[test]
    fn nothing_and_only_a_line_end_are_no_trouble() {
        assert!(lines(&mut Vec::new()).is_empty(), "nothing has no line");
        let mut rest = b"\n".to_vec();
        assert_eq!(lines(&mut rest), [""], "one empty line");
        assert!(rest.is_empty(), "its end is taken too");
    }

    #[test]
    fn a_megabyte_without_a_line_end_stays() {
        let mut rest = vec![b'a'; 1_000_000];
        assert!(lines(&mut rest).is_empty(), "no line ends");
        assert_eq!(rest.len(), 1_000_000, "all of it stays");
    }

    #[test]
    fn lines_over_a_limit_stay_for_the_next_call() {
        let mut rest = b"a\nbb\nccc\nd".to_vec();
        assert_eq!(take_lines(&mut rest, 2, FREE), Ok(vec!["a".to_owned(), "bb".to_owned()]), "two lines");
        assert_eq!(take_lines(&mut rest, 2, FREE), Ok(vec!["ccc".to_owned()]), "the third comes next");
        assert_eq!(rest, b"d", "the unfinished line stays");

        let mut rest = b"aa\nbb\ncc\n".to_vec();
        assert_eq!(take_lines(&mut rest, FREE, 5), Ok(vec!["aa".to_owned(), "bb".to_owned()]), "four bytes of five");
        assert_eq!(rest, b"cc\n", "the line that did not fit stays");
    }

    #[test]
    fn a_line_longer_than_a_text_is_an_error_and_stays() {
        let mut rest = b"abcdef\nx\n".to_vec();
        assert_eq!(take_lines(&mut rest, FREE, 5), Err(BytesError::LineTooLong { max: 5 }), "it is told");
        assert_eq!(rest, b"abcdef\nx\n", "nothing is lost");
    }

    #[test]
    fn any_split_of_a_text_gives_the_same_lines() {
        let mut numbers = Numbers(0x5EED);
        for round in 0..500 {
            let data = numbers.data();
            let mut whole = data.clone();
            let expected = lines(&mut whole);

            let (mut rest, mut found, mut left) = (Vec::new(), Vec::new(), data.as_slice());
            while !left.is_empty() {
                let (chunk, after) = left.split_at(1 + numbers.below(left.len()));
                rest.extend_from_slice(chunk);
                found.append(&mut lines(&mut rest));
                left = after;
            }
            assert_eq!(found, expected, "round {round}: the lines of {data:?}");
            assert_eq!(rest, whole, "round {round}: the rest of {data:?}");
        }
    }

    #[test]
    fn bytes_are_cut_off_only_when_all_are_there() {
        let mut rest = b"abcde".to_vec();
        assert_eq!(take(&mut rest, 2), Ok(Some(b"ab".to_vec())), "the front");
        assert_eq!(take(&mut rest, 4), Ok(None), "three are left");
        assert_eq!(take(&mut rest, i64::MAX), Ok(None), "far too many");
        assert_eq!(rest, b"cde", "nothing was cut");
        assert_eq!(take(&mut rest, 0), Ok(Some(Vec::new())), "none are always there");
        assert_eq!(take(&mut rest, -1), Err(BytesError::Negative(-1)), "no length");
        assert_eq!(take(&mut rest, 3), Ok(Some(b"cde".to_vec())), "all that is left");
        assert!(rest.is_empty(), "the buffer is empty");
    }

    #[test]
    fn a_cut_up_to_a_byte_takes_that_byte_too() {
        let mut rest = vec![1, 2, 0, 3];
        assert_eq!(take_until(&mut rest, 0), Some(vec![1, 2, 0]), "with the zero");
        assert_eq!(take_until(&mut rest, 0), None, "there is no other");
        assert_eq!(rest, [3], "the rest stays");
    }

    #[test]
    fn find_gives_the_first_place_from_a_start() {
        assert_eq!(find(b"abcabc", b"ca", 0), Ok(Some(2)), "two bytes");
        assert_eq!(find(b"abcabc", b"a", 1), Ok(Some(3)), "after the start");
        assert_eq!(find(b"abc", b"x", 0), Ok(None), "not there");
        assert_eq!(find(b"abc", b"abcd", 0), Ok(None), "longer than the data");
        assert_eq!(find(b"abc", b"a", 9), Ok(None), "a start after the end");
        assert_eq!(find(b"abc", b"", 3), Ok(Some(3)), "nothing is at the start");
        assert_eq!(find(b"abc", b"a", -1), Err(BytesError::Outside { at: -1, len: 1, of: 3 }), "no place");
    }

    #[test]
    fn a_number_outside_the_data_says_its_place_and_the_length() {
        assert_eq!(array::<2>(&[1, 2, 3], 1), Ok([2, 3]), "the last two");
        let error = array::<2>(&[1, 2, 3], 2).expect_err("one byte is missing");
        assert_eq!(error.to_string(), "2 bytes at 2 are outside the data, which has 3 bytes", "the message");
        array::<1>(&[1], -1).expect_err("before the data");
        array::<4>(&[1], i64::MAX).expect_err("far after it");
    }

    #[test]
    fn a_field_of_bits_goes_on_in_the_next_bytes() {
        let data = [0b1010_0110, 0b0000_0011, 0xFF];
        assert_eq!(field(&data, 0, 1, 2), Ok(0b11), "inside a byte");
        assert_eq!(field(&data, 0, 6, 4), Ok(0b1110), "over two bytes, the later one higher");
        assert_eq!(field(&data, 0, 8, 8), Ok(3), "from the next byte");
        assert_eq!(field(&data, 1, 0, 16), Ok(0xFF03), "a little-endian number");
        assert_eq!(field(&[0xFF; 9], 0, 7, 63), Ok(i64::MAX), "the widest, over nine bytes");
    }

    #[test]
    fn a_field_outside_the_data_or_too_wide_is_an_error() {
        let outside = BytesError::BitsOutside { at: 0, from: 1, width: 8, of: 1 };
        assert_eq!(field(&[0], 0, 1, 8), Err(outside), "one bit is missing");
        for width in [i64::MIN, -1, 0, 64, i64::MAX] {
            assert_eq!(field(&[0; 16], 0, 0, width), Err(BytesError::FieldWidth(width)), "no width: {width}");
        }
        field(&[0], i64::MAX, i64::MAX, 1).expect_err("far outside");
        field(&[0], 0, -1, 1).expect_err("before the data");
    }

    #[test]
    fn xor_is_the_checksum_of_a_gps_sentence() {
        assert_eq!(xor(b"GPGLL,4916.45,N,12311.12,W,225444,A"), 0x31, "the published sentence");
    }

    #[test]
    fn the_sum_of_bytes_keeps_its_low_byte() {
        assert_eq!(sum8(CHECK), 0xDD, "477 without its high byte");
        assert_eq!(sum8(&[]), 0, "nothing");
    }

    #[test]
    fn the_named_crcs_give_their_published_check_values() {
        assert_eq!(crc8(CHECK), 0xF4, "CRC-8/SMBUS");
        assert_eq!(crc16_modbus(CHECK), 0x4B37, "CRC-16/MODBUS");
        assert_eq!(crc16_ccitt(CHECK), 0x29B1, "CRC-16/IBM-3740");
        assert_eq!(crc32(CHECK), 0xCBF4_3926, "CRC-32/ISO-HDLC");
    }

    #[test]
    fn any_other_crc_gives_its_published_check_value() {
        let ones = i64::from(u32::MAX);
        let known = [
            ("CRC-3/GSM", Crc::new(3, 0x3, 0, false, 0x7), 0x4),
            ("CRC-5/USB", Crc::new(5, 0x05, 0x1F, true, 0x1F), 0x19),
            ("CRC-7/MMC", Crc::new(7, 0x09, 0, false, 0), 0x75),
            ("CRC-8/MAXIM-DOW", Crc::new(8, 0x31, 0, true, 0), 0xA1),
            ("CRC-15/CAN", Crc::new(15, 0x4599, 0, false, 0), 0x059E),
            ("CRC-16/KERMIT", Crc::new(16, 0x1021, 0, true, 0), 0x2189),
            ("CRC-16/XMODEM", Crc::new(16, 0x1021, 0, false, 0), 0x31C3),
            ("CRC-24/OPENPGP", Crc::new(24, 0x86_4CFB, 0xB7_04CE, false, 0), 0x21_CF02),
            ("CRC-32/ISCSI", Crc::new(32, 0x1EDC_6F41, ones, true, ones), 0xE306_9283),
        ];
        for (name, crc, check) in known {
            assert_eq!(crc.expect("its values fit").checksum(CHECK), check, "{name}");
        }
    }

    #[test]
    fn a_crc_whose_values_do_not_fit_is_refused() {
        for width in [i64::MIN, -1, 0, 33, i64::MAX] {
            assert_eq!(Crc::new(width, 0, 0, false, 0), Err(BytesError::CrcWidth(width)), "no width: {width}");
        }
        assert_eq!(Crc::new(8, 0x100, 0, false, 0), Err(BytesError::CrcValue { name: "poly", width: 8 }), "9 bits");
        assert_eq!(Crc::new(8, 7, -1, false, 0), Err(BytesError::CrcValue { name: "init", width: 8 }), "a sign");
        let above = 1_i64 << 32;
        assert_eq!(Crc::new(32, 7, 0, false, above), Err(BytesError::CrcValue { name: "xor_out", width: 32 }), "33 bits");
    }

    #[test]
    fn a_cobs_frame_gives_its_data() {
        assert_eq!(cobs_decode(&[3, 0x11, 0x22, 2, 0x33, 0]), Some(vec![0x11, 0x22, 0, 0x33]), "with its end");
        assert_eq!(cobs_decode(&[1, 1]), Some(vec![0]), "a zero, without its end");
        assert_eq!(cobs_decode(&[1, 0]), Some(Vec::new()), "no data");
        let full: Vec<u8> = (1..=254).collect();
        let frame: Vec<u8> = [&[0xFF], full.as_slice(), &[2, 9]].concat();
        assert_eq!(cobs_decode(&frame), Some([full.as_slice(), &[9]].concat()), "a full block stands for no zero");
    }

    #[test]
    fn a_broken_cobs_frame_gives_nothing() {
        assert_eq!(cobs_decode(&[]), None, "nothing");
        assert_eq!(cobs_decode(&[0]), None, "only an end");
        assert_eq!(cobs_decode(&[5, 1, 2]), None, "a block that goes past the end");
        assert_eq!(cobs_decode(&[3, 1, 0, 2, 5]), None, "a zero inside");
    }

    #[test]
    fn a_slip_frame_gives_its_data() {
        let frame = [SLIP_END, 1, SLIP_ESC, SLIP_ESC_END, SLIP_ESC, SLIP_ESC_ESC, 2, SLIP_END];
        assert_eq!(slip_decode(&frame), Some(vec![1, SLIP_END, SLIP_ESC, 2]), "its escapes are resolved");
        assert_eq!(slip_decode(&[1, 2]), Some(vec![1, 2]), "without its ends");
        assert_eq!(slip_decode(&[SLIP_END, SLIP_END]), Some(Vec::new()), "no data");
    }

    #[test]
    fn a_broken_slip_frame_gives_nothing() {
        assert_eq!(slip_decode(&[1, SLIP_ESC, 7]), None, "an escape of nothing known");
        assert_eq!(slip_decode(&[1, SLIP_ESC]), None, "an escape cut off");
        assert_eq!(slip_decode(&[1, SLIP_END, 2]), None, "two frames");
    }

    #[test]
    fn hex_goes_both_ways() {
        assert_eq!(hex(&[0x00, 0x0A, 0xFF]), "000aff", "two digits each");
        assert_eq!(from_hex("00 0A\nff"), Ok(vec![0x00, 0x0A, 0xFF]), "capitals and spaces");
        assert_eq!(from_hex(""), Ok(Vec::new()), "nothing");
        let every: Vec<u8> = (0..=u8::MAX).collect();
        assert_eq!(from_hex(&hex(&every)), Ok(every), "every byte");
    }

    #[test]
    fn a_text_that_is_no_hex_says_where() {
        assert_eq!(from_hex("0x12"), Err(BytesError::NotHex { found: 'x', at: 1 }), "a prefix");
        assert_eq!(from_hex("ab\u{e9}"), Err(BytesError::NotHex { found: '\u{e9}', at: 2 }), "a letter");
        assert_eq!(from_hex("abc"), Err(BytesError::HalfAByte), "three digits");
    }

    #[test]
    fn bad_bytes_of_a_text_are_shown() {
        assert_eq!(text("25 \u{b0}C".as_bytes()), "25 \u{b0}C", "good text stays");
        assert_eq!(text(&[b'a', 0xFF, 0xC3, b'b']), "a\\xff\\xc3b", "each bad byte");
        let mut rest = vec![0xFE, b'\n'];
        assert_eq!(lines(&mut rest), ["\\xfe"], "a line shows them too");
    }

    #[test]
    fn no_function_panics_for_any_bytes_and_numbers() {
        let mut numbers = Numbers(0xB17E5);
        for _ in 0..20_000 {
            let (data, wanted) = (numbers.data(), numbers.data());
            let (a, b, c) = (numbers.integer(), numbers.integer(), numbers.integer());
            let limit = numbers.below(6);
            returns((take_lines(&mut data.clone(), limit, limit), take(&mut data.clone(), a)));
            returns((find(&data, &wanted, a), field(&data, a, b, c)));
            returns((array::<1>(&data, a), array::<8>(&data, b)));
            returns((cobs_decode(&data), slip_decode(&data), from_hex(&text(&data))));
            returns((xor(&data), sum8(&data), crc8(&data), crc16_modbus(&data), crc16_ccitt(&data), crc32(&data)));
            returns(Crc::new(a, b, c, a > b, 0).map(|crc| crc.checksum(&data)));
            returns(byte(b).map(|last| take_until(&mut data.clone(), last)));
        }
    }

    /// Takes an answer that no test here looks at: the function that gave it did not panic.
    fn returns(answer: impl fmt::Debug) {
        assert!(!format!("{answer:?}").is_empty(), "it answers");
    }
}
