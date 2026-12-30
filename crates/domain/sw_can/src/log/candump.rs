//! The lines of `candump -l`: `(seconds.microseconds) bus id#data`, with `##` and a flags digit for CAN FD, and `#R` for a
//! remote frame. An identifier of three digits is an 11-bit one, of eight a 29-bit one.

use super::{BUS_NAME_MAX, LINE_MAX, LineFault, LogLines, Logged};
use ww_api::prelude::{MaxLen, U4};
use ww_can_bus::{CanId, FrameKind, FrameOwned};
use ww_si::Nanos;

/// The bit of an identifier of eight digits that says the line is an error frame.
const ERROR_BIT: u32 = 0x2000_0000;

/// Reads the lines of `candump -l`; one line needs nothing of those before.
#[derive(Debug, Clone, Copy, Default)]
pub struct Candump;

impl LogLines for Candump {
    fn line(&mut self, line: &[u8]) -> Result<Option<Logged>, LineFault> {
        if line.len() > LINE_MAX.get() as usize {
            return Err(LineFault::TooLong);
        }
        let mut words = line.split(u8::is_ascii_whitespace).filter(|word| !word.is_empty());
        let Some(time) = words.next() else { return Ok(None) };
        let at = time_of(time).ok_or(LineFault::Time)?;
        let bus = words
            .next()
            .and_then(|bus| str::from_utf8(bus).ok())
            .filter(|bus| bus.len() <= BUS_NAME_MAX.get() as usize);
        let bus = bus.ok_or(LineFault::Bus)?.to_owned();
        let frame = frame_of(words.next().ok_or(LineFault::Identifier)?)?;
        // newer versions add the direction
        let is_sent = words.next() == Some(b"T");
        Ok(Some(Logged { at, bus, frame, is_sent }))
    }
}

/// `(1436509052.249713)` in nanoseconds.
fn time_of(word: &[u8]) -> Option<Nanos<i64>> {
    let inner = str::from_utf8(word.strip_prefix(b"(")?.strip_suffix(b")")?).ok()?;
    let (seconds, fraction) = inner.split_once('.')?;
    nanos(seconds, fraction)
}

/// The digits `seconds` and those after its point; more than nine of them are refused.
fn nanos(seconds: &str, fraction: &str) -> Option<Nanos<i64>> {
    let places = u32::try_from(fraction.len()).ok()?;
    let fraction = decimal(fraction)?.checked_mul(10_i64.checked_pow(9_u32.checked_sub(places)?)?)?;
    let whole = decimal(seconds)?.checked_mul(1_000_000_000)?;
    Some(Nanos::new(whole.checked_add(fraction)?))
}

/// The number `text` writes in digits alone, without a sign.
fn decimal(text: &str) -> Option<i64> {
    // a type without a sign takes no minus, but it takes a plus
    let number: u64 = if text.starts_with('+') { None } else { text.parse().ok() }?;
    i64::try_from(number).ok()
}

fn frame_of(word: &[u8]) -> Result<FrameOwned, LineFault> {
    let at = word.iter().position(|byte| *byte == b'#').ok_or(LineFault::Identifier)?;
    let (id, rest) = word.split_at(at);
    let id = id_of(id)?;
    let (kind, digits) = kind_of(rest.get(1..).unwrap_or_default()).ok_or(LineFault::Data)?;
    let data = MaxLen::new(bytes_of(digits)?).map_err(|_more| LineFault::Data)?;
    let frame = FrameOwned { id, kind, data };
    crate::check(&frame).map_err(|_fault| LineFault::Data)?;
    Ok(frame)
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

fn id_of(digits: &[u8]) -> Result<CanId, LineFault> {
    let number = str::from_utf8(digits)
        .ok()
        .filter(|digits| digits.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .and_then(|digits| u32::from_str_radix(digits, 16).ok())
        .ok_or(LineFault::Identifier)?;
    let id = match digits.len() {
        3 => u16::try_from(number).ok().and_then(CanId::standard),
        8 if number & ERROR_BIT != 0 => return Err(LineFault::ErrorFrame),
        8 => CanId::extended(number),
        _ => None,
    };
    id.ok_or(LineFault::Identifier)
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
