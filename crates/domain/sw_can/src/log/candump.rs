//! The lines of `candump -l`: `(seconds.microseconds) bus id#data`, with `##` and a flags digit for CAN FD, and `#R` for a
//! remote frame. An identifier of three digits is an 11-bit one, of eight a 29-bit one or the classes of an error frame.

use super::socketcan::{ERROR_BIT, bus_fault};
use super::{BUS_NAME_MAX, Event, LineFault, LogLines, Logged, frame_of, is_too_long, seconds, words};
use ww_api::prelude::U4;
use ww_can_bus::{CanId, FrameKind};

/// Digits of an identifier of 29 bits.
const EXTENDED_DIGITS: usize = 8;

/// Reads the lines of `candump -l`; one line needs nothing of those before.
#[derive(Debug, Clone, Copy, Default)]
pub struct Candump;

impl LogLines for Candump {
    fn line(&mut self, line: &[u8]) -> Result<Option<Logged>, LineFault> {
        if is_too_long(line) {
            return Err(LineFault::TooLong);
        }
        let mut words = words(line);
        let Some(time) = words.next() else { return Ok(None) };
        let at = time
            .strip_prefix(b"(")
            .and_then(|time| time.strip_suffix(b")"))
            .and_then(seconds)
            .ok_or(LineFault::Time)?;
        let bus = words
            .next()
            .and_then(|bus| str::from_utf8(bus).ok())
            .filter(|bus| bus.len() <= BUS_NAME_MAX.get() as usize);
        let bus = bus.ok_or(LineFault::Bus)?.to_owned();
        let word = words.next().ok_or(LineFault::Identifier)?;
        // newer versions add the direction
        let event = event_of(word, matches!(words.next(), Some(b"T")))?;
        Ok(Some(Logged { at, bus, event }))
    }
}

/// What `word` tells, `id#data`.
fn event_of(word: &[u8], is_sent: bool) -> Result<Event, LineFault> {
    let at = word.iter().position(|byte| *byte == b'#').ok_or(LineFault::Identifier)?;
    let (digits, rest) = word.split_at(at);
    let rest = rest.get(1..).unwrap_or_default();
    let id = number_of(digits).ok_or(LineFault::Identifier)?;
    if digits.len() == EXTENDED_DIGITS && id & ERROR_BIT != 0 {
        return Ok(Event::Fault(bus_fault(id, &bytes_of(rest)?)));
    }
    let id = id_of(digits, id).ok_or(LineFault::Identifier)?;
    let (kind, digits) = kind_of(rest).ok_or(LineFault::Data)?;
    let frame = frame_of(id, kind, bytes_of(digits)?)?;
    Ok(Event::Frame { frame, is_sent })
}

/// The identifier `number` that `digits` write: how many they are tells one of 11 bits from one of 29.
fn id_of(digits: &[u8], number: u32) -> Option<CanId> {
    match digits.len() {
        3 => u16::try_from(number).ok().and_then(CanId::standard),
        EXTENDED_DIGITS => CanId::extended(number),
        _ => None,
    }
}

/// The kind of the frame whose identifier `data` follows after the first `#`, and the digits of its bytes.
fn kind_of(data: &[u8]) -> Option<(FrameKind, &[u8])> {
    if let Some(fd) = data.strip_prefix(b"#") {
        let (flags, digits) = fd.split_first()?;
        let flags = digit(*flags)?;
        Some((FrameKind::Fd { brs: flags & 1 != 0, esi: flags & 2 != 0 }, digits))
    } else if let Some(length) = data.strip_prefix(b"R") {
        Some((FrameKind::Remote { len: remote_length(length)? }, &[]))
    } else if let [digits @ .., b'_', dlc] = data {
        Some((FrameKind::DataLongDlc { dlc: U4::new(digit(*dlc)?)? }, digits))
    } else {
        Some((FrameKind::Data, data))
    }
}

/// The length a remote frame asks for: one digit, or none for 0.
fn remote_length(digits: &[u8]) -> Option<U4> {
    match digits {
        [] => U4::new(0),
        [length] => U4::new(digit(*length)?),
        _ => None,
    }
}

/// The number `digits` write in hex.
fn number_of(digits: &[u8]) -> Option<u32> {
    let digits = str::from_utf8(digits).ok()?;
    let is_hex = digits.bytes().all(|byte| byte.is_ascii_hexdigit());
    if is_hex { u32::from_str_radix(digits, 16).ok() } else { None }
}

/// The bytes `digits` write in hex, with dots between them or without.
fn bytes_of(digits: &[u8]) -> Result<Vec<u8>, LineFault> {
    let digits: Vec<u8> = digits.iter().copied().filter(|byte| *byte != b'.').collect();
    let (pairs, rest) = digits.as_chunks::<2>();
    if !rest.is_empty() {
        return Err(LineFault::Data);
    }
    let byte = |[high, low]: &[u8; 2]| Some(digit(*high)? << 4 | digit(*low)?);
    pairs.iter().map(byte).collect::<Option<_>>().ok_or(LineFault::Data)
}

fn digit(byte: u8) -> Option<u8> {
    char::from(byte).to_digit(16).and_then(|digit| u8::try_from(digit).ok())
}
