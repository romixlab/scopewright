//! Why what is to be exported does not open.

use eventfull_dataset::DatasetError;
use eventfull_export_host::{ExportError, GridError, SamplesError};
use eventfull_store::StoreError;
use sw_capture::CaptureError;
use sw_data_api::RecipesErrorOwned;
use sw_exports_api::ExportRefused;
use sw_project_reader::ProjectError;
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
    /// A table of the project was not read.
    Dataset(DatasetError),
    /// What a table keeps of the recipe that made it was not read.
    Recipe(Box<RecipesErrorOwned>),
}

impl OpenError {
    /// What did not go, without its cause.
    const fn what(&self) -> &'static str {
        match self {
            Self::Refused(_) => "it cannot be exported",
            Self::NotSeries => "the track is no series of numbers",
            Self::Store(_) | Self::Lane(_) | Self::Samples(_) => "the track was not read",
            Self::Spectrum(_) => "the spectrum was not computed",
            Self::Table(_) => "the samples make no table",
            Self::Grid(_) => "the spectrogram makes no table",
            Self::Scales => {
                "The stored numbers of a run have no one exact scale, and this format holds them as stored: take a span of one scale."
            }
            Self::Run(_) => "a run of the track was not read",
            Self::Dataset(_) => "the table was not read",
            Self::Recipe(_) => "how the table was made was not read",
        }
    }
}

impl core::fmt::Display for OpenError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        if let Self::Refused(why) = self {
            return write!(f, "{why}");
        }
        f.write_str(self.what())?;
        match core::error::Error::source(self) {
            Some(cause) => write!(f, ": {cause}"),
            None => Ok(()),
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
            Self::Dataset(e) => Some(e),
            Self::Recipe(e) => Some(e),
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

impl From<DatasetError> for OpenError {
    fn from(error: DatasetError) -> Self {
        Self::Dataset(error)
    }
}

impl From<RecipesErrorOwned> for OpenError {
    fn from(error: RecipesErrorOwned) -> Self {
        Self::Recipe(Box::new(error))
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
