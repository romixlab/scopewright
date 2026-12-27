//! Why a table is not made of a track.

use core::fmt;
use eventfull_dataset::DatasetError;
use sw_api_types::LookupError;
use sw_data::import::{ImportError, SinkError};
use sw_data_api::DataError;
use sw_export::OpenError;
use sw_session_api::ExportRefused;

/// Why a table cannot be made as it was asked for.
#[derive(Debug)]
pub enum Refusal {
    /// The answer of a command on data.
    Data(DataError),
    /// What was asked cannot be, for this reason.
    Argument(String),
    /// The project does not read.
    Unread(OpenError),
}

impl From<DataError> for Refusal {
    fn from(error: DataError) -> Self {
        Self::Data(error)
    }
}

impl From<OpenError> for Refusal {
    fn from(error: OpenError) -> Self {
        match error {
            OpenError::Refused(ExportRefused::WrongTrack) | OpenError::NotSeries => Self::Data(DataError::WrongTrack),
            // the text of an export speaks of a spectrum
            OpenError::Refused(ExportRefused::TooShort { min }) if min.get() <= 1 => {
                Self::Argument("the track holds no sample over the span".to_owned())
            }
            OpenError::Refused(why) => Self::Argument(why.to_string()),
            other => Self::Unread(other),
        }
    }
}

/// The answer to a track that the session does not hold.
pub(crate) fn unknown_track() -> Refusal {
    Refusal::Data(DataError::Lookup { lookup: LookupError::UnknownTrack })
}

/// Why the rows of a table came to an end.
#[derive(Debug)]
pub(crate) enum Broken {
    /// The track holds nothing over the span that such a table is made of.
    Nothing(&'static str),
    /// The table would be too large.
    TooLarge(&'static str),
    /// The app broke off, by a fault of its own.
    Off,
}

impl fmt::Display for Broken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Nothing(why) | Self::TooLarge(why) => f.write_str(why),
            Self::Off => f.write_str("it broke off, which is a fault of the app"),
        }
    }
}

impl core::error::Error for Broken {}

/// `error` as the end of the job.
pub(crate) fn failed(error: impl Into<Box<dyn core::error::Error + Send + Sync>>) -> ImportError {
    ImportError::Sink(SinkError::Failed(error.into()))
}

/// Why the job failed, for the list of jobs: what a track or a project says, without a word on files.
pub(crate) fn why(error: &ImportError) -> String {
    match error {
        ImportError::Sink(SinkError::Failed(error)) => error.to_string(),
        ImportError::Sink(SinkError::Refused(DatasetError::Store(_))) => sw_imports::job_error(error),
        ImportError::Sink(SinkError::Refused(error)) => format!("the project does not take the table: {error}"),
        other => sw_imports::job_error(other),
    }
}
