//! Why a tape could not be opened, changed or written.

use crate::buses::BusError;
use crate::who::WhoError;
use sw_capture::CaptureError;

/// A tape could not be opened, or an act not written on it.
#[derive(Debug)]
pub enum TapeError {
    /// No such tape or run in the session.
    Unknown,
    /// The session holds [crate::TAPES_MAX] tapes.
    TooMany {
        /// The most tapes allowed.
        max: usize,
    },
    /// The tape holds [RUNS_MAX](crate::RUNS_MAX) runs.
    Full {
        /// The most runs allowed.
        max: usize,
    },
    /// A track named shares its run with tracks not named: a run moves whole.
    PartOfRun,
    /// The store refused the tape's run.
    Capture(CaptureError),
    /// The act could not be written on the Who track.
    Who(WhoError),
    /// The I2C transaction could not be written on its bus's track.
    Bus(BusError),
    /// A recording runs, so the tapes' runs cannot close.
    Recording,
    /// The tape does not encode as the project's item.
    Encode(ww_api::shrink_wrap::Error),
    /// The project has no id left for a new item.
    ItemIds,
    /// Another project opened while a file was written into the session's store.
    Moved,
}

impl core::fmt::Display for TapeError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            TapeError::Unknown => f.write_str("no such tape or run in the session"),
            TapeError::TooMany { max } => write!(f, "the session holds {max} tapes, the most it may"),
            TapeError::Full { max } => write!(f, "the tape holds {max} runs, the most it may"),
            TapeError::PartOfRun => f.write_str("a track shares its run with tracks not named; a run moves whole"),
            TapeError::Capture(_) => f.write_str("the store refused the tape"),
            TapeError::Who(_) => f.write_str("the act could not be written on the Who track"),
            TapeError::Bus(_) => f.write_str("the I2C transaction could not be written on its bus's track"),
            TapeError::Recording => f.write_str("a recording runs"),
            TapeError::Encode(_) => f.write_str("the tape does not encode as the project's item"),
            TapeError::ItemIds => f.write_str("the project has no id left for a new item"),
            TapeError::Moved => f.write_str("another project opened while the file was written"),
        }
    }
}

impl core::error::Error for TapeError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            TapeError::Unknown
            | TapeError::TooMany { .. }
            | TapeError::Full { .. }
            | TapeError::PartOfRun
            | TapeError::Recording
            | TapeError::ItemIds
            | TapeError::Moved => None,
            TapeError::Capture(e) => Some(e),
            TapeError::Who(e) => Some(e),
            TapeError::Bus(e) => Some(e),
            TapeError::Encode(e) => Some(e),
        }
    }
}
