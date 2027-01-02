//! Why a capture that was armed did not come whole.

use core::fmt;
use sw_logic::{ChunkFault, TakeError};
use sw_session::{ItemError, TapeError};
use wire_weaver::call::Error;
use ww_logic_analyzer::LaError;

/// Why a capture ended without its lane. What it wrote is taken back.
#[derive(Debug)]
pub(crate) enum Failure {
    /// A person or an agent stopped it.
    Cancelled,
    /// The device does not answer, or left.
    Device(Error),
    /// The device refused to give its samples.
    Refused(LaError),
    /// The device said something no capture has.
    Chunk(ChunkFault),
    /// The device dropped the capture before it was read.
    Dropped,
    /// The device says a state this version does not know, or no usable rate.
    Unknown(&'static str),
    /// The session has no room for a run.
    Tape(TapeError),
    /// The samples were not stored.
    Write(TakeError),
    /// The project does not take the capture.
    Item(ItemError),
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => f.write_str("cancelled"),
            Self::Device(error) => write!(f, "the device does not answer: {error}"),
            Self::Refused(error) => write!(f, "the device gives no samples: {error}"),
            Self::Chunk(fault) => write!(f, "{fault}"),
            Self::Dropped => f.write_str("the device dropped the capture"),
            Self::Unknown(what) => f.write_str(what),
            Self::Tape(error) => write!(f, "{error}"),
            Self::Write(error) => write!(f, "{error}"),
            Self::Item(error) => write!(f, "{error}"),
        }
    }
}

impl core::error::Error for Failure {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Device(error) => Some(error),
            Self::Chunk(fault) => Some(fault),
            Self::Tape(error) => Some(error),
            Self::Write(error) => Some(error),
            Self::Item(error) => Some(error),
            Self::Cancelled | Self::Refused(_) | Self::Dropped | Self::Unknown(_) => None,
        }
    }
}

impl From<ChunkFault> for Failure {
    fn from(fault: ChunkFault) -> Self {
        Self::Chunk(fault)
    }
}

impl From<TakeError> for Failure {
    fn from(error: TakeError) -> Self {
        Self::Write(error)
    }
}
