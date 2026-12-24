//! Why what is to be exported does not open.

use eventfull_export_base::HeadError;
use eventfull_store::StoreError;
use sw_capture::CaptureError;
use sw_session_api::ExportRefused;
use sw_sound::SoundError;

/// Why what is to be exported does not open.
#[derive(Debug)]
pub enum OpenError {
    /// The caller asked for what cannot be exported.
    Refused(ExportRefused),
    /// The track is no series of numbers, or not in the session.
    NotSeries,
    /// The store refused a read.
    Store(StoreError),
    /// A lane did not open.
    Lane(CaptureError),
    /// The spectrum was not computed.
    Spectrum(SoundError),
    /// The table does not fit the limits of an export.
    Table(HeadError),
}

impl core::fmt::Display for OpenError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Refused(why) => write!(f, "{why}"),
            Self::NotSeries => f.write_str("the track is no series of numbers"),
            Self::Store(e) => write!(f, "the track was not read: {e}"),
            Self::Lane(e) => write!(f, "the track was not read: {e}"),
            Self::Spectrum(e) => write!(f, "the spectrum was not computed: {e}"),
            Self::Table(e) => write!(f, "the table was refused: {e}"),
        }
    }
}

impl core::error::Error for OpenError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Store(e) => Some(e),
            Self::Lane(e) => Some(e),
            Self::Spectrum(e) => Some(e),
            Self::Table(e) => Some(e),
            Self::Refused(_) | Self::NotSeries => None,
        }
    }
}
