//! Why a take of a camera could not be written.

use eventfull_packets::PacketTrackError;
use sw_capture::CaptureError;
use sw_capture::eventfull_store::StoreError;
use ww_api::shrink_wrap;

/// Why a take of a camera did not begin or go on.
#[derive(Debug)]
pub enum CameraTakeError {
    /// The run could not be begun, sealed or closed.
    Capture(CaptureError),
    /// The store refused a frame's mark or an event.
    Store(StoreError),
    /// The packet track refused a frame.
    Packets(PacketTrackError),
    /// What stands beside the frames does not encode.
    Encode(shrink_wrap::Error),
    /// The camera sends raw pictures, which are not recorded.
    Raw,
    /// The frame's time cannot be placed.
    Time,
}

impl core::fmt::Display for CameraTakeError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Capture(error) => write!(f, "the camera's run could not be written: {error}"),
            Self::Store(error) => write!(f, "what stands beside a frame could not be written: {error}"),
            Self::Packets(error) => write!(f, "a frame could not be written: {error}"),
            Self::Encode(error) => write!(f, "what stands beside a frame does not encode: {error:?}"),
            Self::Raw => f.write_str("the camera sends raw pictures, which are not recorded: choose another size"),
            Self::Time => f.write_str("a frame has a time that cannot be"),
        }
    }
}

impl std::error::Error for CameraTakeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Capture(error) => Some(error),
            Self::Store(error) => Some(error),
            Self::Packets(error) => Some(error),
            Self::Encode(_) | Self::Raw | Self::Time => None,
        }
    }
}

impl From<CaptureError> for CameraTakeError {
    fn from(error: CaptureError) -> Self {
        Self::Capture(error)
    }
}

impl From<StoreError> for CameraTakeError {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

impl From<PacketTrackError> for CameraTakeError {
    fn from(error: PacketTrackError) -> Self {
        Self::Packets(error)
    }
}

impl From<shrink_wrap::Error> for CameraTakeError {
    fn from(error: shrink_wrap::Error) -> Self {
        Self::Encode(error)
    }
}
