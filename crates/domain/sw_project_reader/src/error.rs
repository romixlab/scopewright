//! Why a part of a project did not read, and what kind of failure that is for a program to act on.

use crate::Named;
use eventfull_dataset::{DatasetError, StoreFailure};
use eventfull_store::StoreError;
use std::io;
use sw_capture::CaptureError;
use sw_reader::{ReadError, SamplesError, StoredError};
use sw_session::TapeError;

/// Why a part of a project did not read.
#[derive(Debug)]
pub enum ProjectError {
    /// The project did not open.
    Open(CaptureError),
    /// Its recordings were not listed.
    Tapes(TapeError),
    /// The store did not read.
    Store(StoreError),
    /// The samples of a series did not read.
    Samples(SamplesError),
    /// The events of a track did not read.
    Events(ReadError),
    /// The type of a track's events did not read, so none of them does.
    Type(StoredError),
    /// A table or a grid did not read.
    Dataset(DatasetError),
    /// A part contradicts itself or the rest of the project: what it is, and what is wrong.
    Damaged(String),
    /// A part is not all there: it is still written, or its writer went away.
    Unfinished(String),
    /// More was asked for than one read gives.
    TooMuch {
        /// What there is too much of.
        what: &'static str,
        /// The most one read gives.
        max: u64,
    },
    /// The call does not fit what it was made on.
    Refused(String),
    /// A name leads to nothing, or to several things.
    Name(Named),
}

/// What kind of failure a [ProjectError] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    /// Bytes of the file do not read, or contradict each other.
    Damaged,
    /// A part is not there yet, or not any more.
    Unfinished,
    /// The system refused a file.
    Io(io::ErrorKind),
    /// More was asked for than one read gives.
    TooMuch,
    /// The call does not fit what it was made on.
    Refused,
    /// Nothing has the name asked for.
    Unknown,
    /// Several things have the name asked for.
    Ambiguous,
}

impl ProjectError {
    /// What kind of failure it is.
    pub fn kind(&self) -> ErrorKind {
        match self {
            Self::Open(CaptureError::Store(error)) | Self::Store(error) => of_store(error),
            Self::Tapes(TapeError::Capture(CaptureError::Store(error))) => of_store(error),
            Self::Samples(error) => of_samples(error),
            Self::Events(ReadError::Store(error)) => of_store(error),
            Self::Dataset(DatasetError::Store(StoreFailure(error))) => of_store(error),
            Self::Open(_) | Self::Tapes(_) | Self::Type(_) | Self::Dataset(_) | Self::Damaged(_) => ErrorKind::Damaged,
            Self::Unfinished(_) => ErrorKind::Unfinished,
            Self::Events(ReadError::TooManyLate { .. }) | Self::TooMuch { .. } => ErrorKind::TooMuch,
            Self::Refused(_) => ErrorKind::Refused,
            // the name may be that of a track in a file that does not read
            Self::Name(named) if named.count == 0 && named.lost.missing > 0 => ErrorKind::Io(io::ErrorKind::NotFound),
            Self::Name(named) if named.count == 0 && named.lost.damaged > 0 => ErrorKind::Damaged,
            Self::Name(named) if named.count == 0 => ErrorKind::Unknown,
            Self::Name(_) => ErrorKind::Ambiguous,
        }
    }

    /// The whole story in one line: what failed, then each cause.
    pub fn text(&self) -> String {
        let mut text = self.to_string();
        let mut cause = core::error::Error::source(self);
        while let Some(error) = cause {
            let said = error.to_string();
            // an error that tells its cause already
            if !text.contains(&said) {
                text = format!("{text}: {said}");
            }
            cause = error.source();
        }
        text
    }
}

fn of_store(error: &StoreError) -> ErrorKind {
    match error {
        StoreError::Io { error, .. } | StoreError::Output(error) => ErrorKind::Io(error.kind()),
        StoreError::NoLongerHeld { .. } => ErrorKind::Unfinished,
        StoreError::Reference(_) => ErrorKind::Io(io::ErrorKind::NotFound),
        _ => ErrorKind::Damaged,
    }
}

fn of_samples(error: &SamplesError) -> ErrorKind {
    match error {
        SamplesError::Store(error) => of_store(error),
        SamplesError::Damaged(_) => ErrorKind::Damaged,
        SamplesError::NoFile => ErrorKind::Io(io::ErrorKind::NotFound),
        SamplesError::NotHeld(_) => ErrorKind::Unfinished,
        SamplesError::TooManyPieces { .. } => ErrorKind::TooMuch,
        SamplesError::NotNumbers | SamplesError::NoLane { .. } | SamplesError::WrongRoom { .. } => ErrorKind::Refused,
    }
}

impl core::fmt::Display for ProjectError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Open(_) => f.write_str("the file did not open as a project"),
            Self::Tapes(_) => f.write_str("the recordings of the project were not listed"),
            Self::Store(_) => f.write_str("the project did not read"),
            Self::Samples(_) => f.write_str("the samples did not read"),
            Self::Events(_) => f.write_str("the events did not read"),
            Self::Type(_) => f.write_str("the type of the events did not read"),
            Self::Dataset(_) => f.write_str("the table or grid did not read"),
            Self::Damaged(why) | Self::Unfinished(why) | Self::Refused(why) => f.write_str(why),
            Self::TooMuch { what, max } => write!(f, "more than {max} {what} at once: ask for less"),
            Self::Name(named) => write!(f, "{named}"),
        }
    }
}

impl core::error::Error for ProjectError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Open(error) => Some(error),
            Self::Tapes(error) => Some(error),
            Self::Store(error) => Some(error),
            Self::Samples(error) => Some(error),
            Self::Events(error) => Some(error),
            Self::Type(error) => Some(error),
            Self::Dataset(error) => Some(error),
            Self::Name(named) => Some(named),
            Self::Damaged(_) | Self::Unfinished(_) | Self::TooMuch { .. } | Self::Refused(_) => None,
        }
    }
}

/// Makes each error a [ProjectError] by the variant that wraps it.
macro_rules! wraps {
    ($($error:ty => $variant:ident),+ $(,)?) => {
        $(impl From<$error> for ProjectError {
            fn from(error: $error) -> Self {
                Self::$variant(error)
            }
        })+
    };
}

wraps! {
    CaptureError => Open,
    TapeError => Tapes,
    StoreError => Store,
    SamplesError => Samples,
    ReadError => Events,
    StoredError => Type,
    DatasetError => Dataset,
    Named => Name,
}
