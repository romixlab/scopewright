//! Why what is to be exported does not open.

use eventfull_export_host::{ExportError, GridError, SamplesError};
use eventfull_store::StoreError;
use sw_capture::CaptureError;
use sw_project_reader::ProjectError;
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
    /// The samples of the track were not read.
    Samples(sw_reader::SamplesError),
    /// The samples do not make a table.
    Table(SamplesError),
    /// The levels of a spectrogram do not make a table.
    Grid(GridError),
    /// A format that holds numbers as stored is given a run whose numbers have no one exact scale.
    Scales,
    /// A run of the track does not say when it starts.
    Run(Box<ProjectError>),
}

impl core::fmt::Display for OpenError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Refused(why) => write!(f, "{why}"),
            Self::NotSeries => f.write_str("the track is no series of numbers"),
            Self::Store(e) => write!(f, "the track was not read: {e}"),
            Self::Lane(e) => write!(f, "the track was not read: {e}"),
            Self::Spectrum(e) => write!(f, "the spectrum was not computed: {e}"),
            Self::Samples(e) => write!(f, "the track was not read: {e}"),
            Self::Table(e) => write!(f, "the samples make no table: {e}"),
            Self::Grid(e) => write!(f, "the spectrogram makes no table: {e}"),
            Self::Scales => f.write_str(
                "The stored numbers of a run have no one exact scale, and this format holds them as stored: take a span of one scale.",
            ),
            Self::Run(e) => write!(f, "a run of the track was not read: {e}"),
        }
    }
}

impl core::error::Error for OpenError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Store(e) => Some(e),
            Self::Lane(e) => Some(e),
            Self::Spectrum(e) => Some(e),
            Self::Samples(e) => Some(e),
            Self::Table(e) => Some(e),
            Self::Grid(e) => Some(e),
            Self::Run(e) => Some(e),
            Self::Refused(_) | Self::NotSeries | Self::Scales => None,
        }
    }
}

/// Why an export left no file.
#[derive(Debug)]
pub enum WriteError {
    /// What is to be exported did not open.
    Open(OpenError),
    /// It was not read or not written, or stopped.
    Export(ExportError),
}

impl core::fmt::Display for WriteError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Open(e) => write!(f, "{e}"),
            Self::Export(e) => write!(f, "{e}"),
        }
    }
}

impl core::error::Error for WriteError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Open(e) => Some(e),
            Self::Export(e) => Some(e),
        }
    }
}

impl From<ProjectError> for OpenError {
    fn from(error: ProjectError) -> Self {
        Self::Run(Box::new(error))
    }
}

impl From<ExportError> for WriteError {
    fn from(error: ExportError) -> Self {
        Self::Export(error)
    }
}

impl From<OpenError> for WriteError {
    fn from(error: OpenError) -> Self {
        Self::Open(error)
    }
}
