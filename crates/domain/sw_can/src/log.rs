//! CAN logs of other programs (CAN-8): the text of `candump -l` ([Candump]), Vector's ASC ([Asc]) and the packets of a
//! capture on Linux ([captured]).
//!
//! [format_of] knows a text log by its first lines. [LineCutter] cuts the file into lines as its pieces come, with
//! [LINE_MAX] in force, so no file is ever whole in memory. A line with a mistake costs that line alone, and [LostLines]
//! tells of it. What a log says of errors on the bus is a [BusFault] of the bus, not a mistake.

mod asc;
mod candump;
mod lines;
mod socketcan;

pub use asc::Asc;
pub use candump::Candump;
pub use lines::{LineCutter, LostLines, TOLD_MAX};
pub use socketcan::captured;

use core::fmt;
use ww_api::prelude::MaxLen;
use ww_can_bus::{BusError, CanId, Direction, FrameKind, FrameOwned, Phase, ProtocolError, Status};
use ww_si::{Bytes, Nanos};

/// Longest line looked at. The longest of candump is a CAN FD frame with 64 bytes.
pub const LINE_MAX: Bytes<u32> = Bytes::new(1_024);
/// Longest name of a bus in a log.
pub const BUS_NAME_MAX: Bytes<u32> = Bytes::new(64);

/// The log formats told apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogFormat {
    /// `(1436509052.249713) vcan0 044#2A366C2BBA`
    Candump,
    /// Vector's ASC, whose lines after the head begin with a time and a channel.
    Asc,
}

/// What a log tells of a bus at one moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Logged {
    /// When it was on the bus: since 1 Jan 1970 in a log that says so, else since the start of the log.
    pub at: Nanos<i64>,
    /// The bus as the log names it: `vcan0`, `1`.
    pub bus: String,
    /// What it tells.
    pub event: Event,
}

/// What happened on a bus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// A frame, one that a bus can carry.
    Frame {
        frame: FrameOwned,
        /// Whether the logging program sent it itself.
        is_sent: bool,
    },
    /// Something went wrong.
    Fault(BusFault),
}

/// What an error frame of a log tells: at least one of the three.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BusFault {
    /// An error on the bus. Its kind is [UNSPECIFIC] where the log does not say it.
    pub error: Option<BusError>,
    /// The state the controller went to.
    pub status: Option<Status>,
    /// Whether the controller lost received frames. No log says how many.
    pub is_overrun: bool,
}

/// The kind of an error whose log says only that there was one: a number no kind has.
pub const UNSPECIFIC: ProtocolError = ProtocolError::Unknown(15);

impl BusFault {
    /// An error on the bus of the `kind`, while the controller did `dir`.
    const fn error(kind: ProtocolError, dir: Direction) -> Self {
        // no log says the phase
        let error = BusError { kind, phase: Phase::Arbitration, dir };
        Self { error: Some(error), status: None, is_overrun: false }
    }
}

/// Why a line of a text log, or a packet of a capture, does not read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineFault {
    /// It is longer than [LINE_MAX].
    TooLong,
    /// Its time does not read.
    Time,
    /// Its bus has no name, or one longer than [BUS_NAME_MAX].
    Bus,
    /// Its identifier does not read.
    Identifier,
    /// Its data does not read, or no frame has so much.
    Data,
}

impl fmt::Display for LineFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLong => write!(f, "it is longer than {} bytes", LINE_MAX.get()),
            Self::Time => f.write_str("its time does not read"),
            Self::Bus => f.write_str("its bus has no name that fits"),
            Self::Identifier => f.write_str("its identifier does not read"),
            Self::Data => f.write_str("its data does not read"),
        }
    }
}

impl core::error::Error for LineFault {}

/// Reads the lines of one log in order.
pub trait LogLines: Send {
    /// What the next line tells, without its line end; `None` for one that tells nothing of a bus: empty, a comment, the
    /// head. A line longer than [LINE_MAX] may come cut, to one byte more than that.
    ///
    /// # Errors
    ///
    /// Why the line does not read; the next one may.
    fn line(&mut self, line: &[u8]) -> Result<Option<Logged>, LineFault>;

    /// When the log says it starts, once its head was read: `2026-12-30 10:00:00.250`, on the clock of its writer, whose zone
    /// it does not name. `None` for a log whose times count from 1970, and for one that does not say.
    fn date(&self) -> Option<&str> {
        None
    }
}

/// The format of the log that begins with `head`; `None` for no log known.
#[must_use]
pub fn format_of(head: &[u8]) -> Option<LogFormat> {
    let mut lines = head.split(|byte| *byte == b'\n').map(<[u8]>::trim_ascii).filter(|line| !line.is_empty());
    let first = lines.next()?;
    if first.starts_with(b"(") {
        return matches!(Candump.line(first), Ok(Some(_))).then_some(LogFormat::Candump);
    }
    // a table may have a column called so
    let is_asc = first.starts_with(b"date ") && lines.next().is_some_and(|line| line.starts_with(b"base "));
    is_asc.then_some(LogFormat::Asc)
}

/// What reads a log of `format`.
#[must_use]
pub fn reader(format: LogFormat) -> Box<dyn LogLines> {
    match format {
        LogFormat::Candump => Box::new(Candump),
        LogFormat::Asc => Box::new(Asc::default()),
    }
}

/// The words of `line`.
fn words(line: &[u8]) -> impl Iterator<Item = &[u8]> {
    line.split(u8::is_ascii_whitespace).filter(|word| !word.is_empty())
}

/// Whether `line` is longer than [LINE_MAX].
const fn is_too_long(line: &[u8]) -> bool {
    line.len() > LINE_MAX.get() as usize
}

/// `1436509052.249713` seconds; more than nine digits after the point are refused.
fn seconds(word: &[u8]) -> Option<Nanos<i64>> {
    let (seconds, fraction) = str::from_utf8(word).ok()?.split_once('.')?;
    let whole = decimal(seconds)?.checked_mul(1_000_000_000)?;
    Some(Nanos::new(whole.checked_add(fraction_of(fraction)?.get())?))
}

/// The part of a second that `digits` write behind the point, nine of them at most.
fn fraction_of(digits: &str) -> Option<Nanos<i64>> {
    let places = u32::try_from(digits.len()).ok()?;
    let step = 10_i64.checked_pow(9_u32.checked_sub(places)?)?;
    decimal(digits)?.checked_mul(step).map(Nanos::new)
}

/// The number `text` writes in digits alone, without a sign.
fn decimal(text: &str) -> Option<i64> {
    // a type without a sign takes no minus, but it takes a plus
    let number: u64 = if text.starts_with('+') { None } else { text.parse().ok() }?;
    i64::try_from(number).ok()
}

/// The frame of these parts, if a bus can carry it.
fn frame_of(id: CanId, kind: FrameKind, data: Vec<u8>) -> Result<FrameOwned, LineFault> {
    let data = MaxLen::new(data).map_err(|_more| LineFault::Data)?;
    let frame = FrameOwned { id, kind, data };
    crate::check(&frame).map_err(|_fault| LineFault::Data)?;
    Ok(frame)
}
