//! CAN logs of other programs, read a line at a time (CAN-8): the text of `candump -l` ([Candump]) and Vector's ASC.
//!
//! [format_of] knows a log by its first lines. A line with a mistake costs that line alone. Whoever reads the file splits it
//! into lines, with [LINE_MAX] in force, so no file is ever whole in memory.

mod candump;

pub use candump::Candump;

use core::fmt;
use ww_can_bus::FrameOwned;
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

/// A frame of a log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Logged {
    /// When it was on the bus: since 1 Jan 1970 in a log that says so, else since the start of the log.
    pub at: Nanos<i64>,
    /// The bus as the log names it: `vcan0`, `1`.
    pub bus: String,
    pub frame: FrameOwned,
    /// Whether the logging program sent it itself.
    pub is_sent: bool,
}

/// Why a line gives no frame.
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
    /// It tells of an error on the bus, which is not read yet.
    ErrorFrame,
}

impl fmt::Display for LineFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLong => write!(f, "it is longer than {} bytes", LINE_MAX.get()),
            Self::Time => f.write_str("its time does not read"),
            Self::Bus => f.write_str("its bus has no name that fits"),
            Self::Identifier => f.write_str("its identifier does not read"),
            Self::Data => f.write_str("its data does not read"),
            Self::ErrorFrame => f.write_str("it is an error frame, which is not supported yet"),
        }
    }
}

impl core::error::Error for LineFault {}

/// Reads the lines of one log in order.
pub trait LogLines: Send {
    /// The frame of the next line, without its line end; `None` for one that holds none: empty, a comment, the head.
    ///
    /// # Errors
    ///
    /// Why the line does not read; the next one may.
    fn line(&mut self, line: &[u8]) -> Result<Option<Logged>, LineFault>;
}

/// The format of the log that begins with `head`; `None` for no log known.
#[must_use]
pub fn format_of(head: &[u8]) -> Option<LogFormat> {
    let mut lines = head.split(|byte| *byte == b'\n').map(<[u8]>::trim_ascii).filter(|line| !line.is_empty());
    let first = lines.next()?;
    if first.starts_with(b"(") {
        return matches!(Candump.line(first), Ok(Some(_)) | Err(LineFault::ErrorFrame)).then_some(LogFormat::Candump);
    }
    first.starts_with(b"date ").then_some(LogFormat::Asc)
}

/// What reads a log of `format`; `None` for a format this build only knows by name.
// TODO(CAN-8): read ASC
#[must_use]
pub fn reader(format: LogFormat) -> Option<Box<dyn LogLines>> {
    match format {
        LogFormat::Candump => Some(Box::new(Candump)),
        LogFormat::Asc => None,
    }
}
