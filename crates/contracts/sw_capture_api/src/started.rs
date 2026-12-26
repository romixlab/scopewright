//! What a recording asked for came to: the run it is on, and the sources that did not open, each with why.

use crate::{CaptureError, RECORD_SOURCES_MAX};
#[cfg(feature = "std")]
use sw_api_types::SourceRefOwned;
use sw_api_types::{RunId, SourceRef, TapeId, TapeRun};
use ww_api::prelude::*;

/// Longest text that says why a source did not open, in bytes.
pub const REFUSAL_WHY_MAX: usize = 256;

/// A recording that runs, and the sources asked for that are not in it.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct RecordStarted<'i> {
    /// The tape it goes onto.
    pub tape: TapeId,
    /// Its run.
    pub run: RunId,
    /// The sources that did not open and are not recorded; empty when all are.
    pub refused: MaxLen<RefVec<'i, RefusedSource<'i>>, RECORD_SOURCES_MAX>,
}

/// A source that did not open for a recording.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct RefusedSource<'i> {
    /// The source.
    pub source: SourceRef<'i>,
    /// Why it did not open.
    pub why: Refusal<'i>,
}

/// Why a source did not open for a recording.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum Refusal<'i> {
    /// The device lists it and does not have it. Asking again helps only once the device is connected again, such as
    /// with another firmware.
    NotOnDevice,
    /// The device is busy: asking again later may work.
    Busy,
    /// The device did not answer, or is gone: asking again may work.
    NoAnswer,
    /// Another reason.
    Other {
        /// The reason, in a sentence.
        why: MaxLen<&'i str, REFUSAL_WHY_MAX>,
    },
}

/// Why nothing new records.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum RecordError<'i> {
    /// The recording was refused as a whole, before a source was opened or as it was to start.
    Capture {
        /// Why.
        error: CaptureError,
    },
    /// None of the sources opened.
    NoneOpened {
        /// Each of them, with why.
        refused: MaxLen<RefVec<'i, RefusedSource<'i>>, RECORD_SOURCES_MAX>,
    },
}
ww_api::api_error!(RecordError<'i>);
#[cfg(feature = "std")]
ww_api::api_error!(RecordErrorOwned);

#[cfg(feature = "std")]
impl RecordStartedOwned {
    /// The run it is on, with its tape.
    #[must_use]
    pub const fn at(&self) -> TapeRun {
        TapeRun { tape: self.tape, run: self.run }
    }
}

#[cfg(feature = "std")]
impl From<CaptureError> for RecordErrorOwned {
    fn from(error: CaptureError) -> Self {
        Self::Capture { error }
    }
}

#[cfg(feature = "std")]
impl core::fmt::Display for RefusalOwned {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::NotOnDevice => f.write_str("the device does not have it"),
            Self::Busy => f.write_str("the device is busy"),
            Self::NoAnswer => f.write_str("the device did not answer"),
            Self::Other { why } => f.write_str(why),
            Self::Unknown(_) => f.write_str("for a reason this program does not know"),
        }
    }
}

#[cfg(feature = "std")]
impl core::fmt::Display for RecordErrorOwned {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Capture { error } => core::fmt::Display::fmt(error, f),
            Self::NoneOpened { refused } => {
                f.write_str("no source opened")?;
                for (nth, RefusedSourceOwned { source, why }) in refused.iter().enumerate() {
                    let before = if nth == 0 { ": " } else { "; " };
                    write!(f, "{before}{} {}: {why}", source.role.0.as_str(), source.path.as_str())?;
                }
                Ok(())
            }
            Self::Unknown(_) => f.write_str("nothing records, for a reason this program does not know"),
        }
    }
}
