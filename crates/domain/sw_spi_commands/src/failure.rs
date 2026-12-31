//! Why a watch ended.

use core::fmt;
use sw_capture::CaptureError;
use sw_session::TapeError;
use wire_weaver::call::Error;

/// Why a watch ended. The transfers recorded until then stay, but for [Self::Closed].
#[derive(Debug)]
pub(crate) enum Failure {
    /// A person or an agent stopped it.
    Cancelled,
    /// The device does not answer, or left.
    Device(Error),
    /// The device ended the stream of its monitor.
    Ended,
    /// The project the transfers go to closed.
    Closed,
    /// The device sent a frame that does not decode.
    Frame(Error),
    /// A transfer does not encode as an item.
    Encode(ww_api::shrink_wrap::Error),
    /// The store refused the track or a transfer.
    Store(CaptureError),
    /// The session has no room for the recording.
    Tape(TapeError),
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => f.write_str("cancelled"),
            Self::Device(error) => write!(f, "the device does not answer: {error}"),
            Self::Ended => f.write_str("the device ended the monitor"),
            Self::Closed => f.write_str("the project closed"),
            Self::Frame(error) => write!(f, "the device sent a frame that does not decode: {error}"),
            Self::Encode(error) => write!(f, "a transfer does not encode as an item: {error:?}"),
            Self::Store(error) => write!(f, "{error}"),
            Self::Tape(error) => write!(f, "{error}"),
        }
    }
}

impl core::error::Error for Failure {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Device(error) | Self::Frame(error) => Some(error),
            Self::Store(error) => Some(error),
            Self::Tape(error) => Some(error),
            Self::Cancelled | Self::Ended | Self::Closed | Self::Encode(_) => None,
        }
    }
}

impl From<CaptureError> for Failure {
    fn from(error: CaptureError) -> Self {
        Self::Store(error)
    }
}
