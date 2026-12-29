//! Why an import stopped.

use crate::SoundError;
use core::sync::atomic::{AtomicU64, Ordering};
use eventfull_feed::RunsError;
use eventfull_feed_store::OutputError;
use std::sync::{Mutex, PoisonError};
use ww_si::Count;
use ww_si::units::Sample;

/// Why the app does not take a sound that comes from a reader.
#[derive(Debug)]
#[non_exhaustive]
pub enum ImportFault {
    /// The run does not take it, or the disk has no room for it.
    Output(OutputError),
    /// The run did not begin or end.
    Runs(RunsError),
    /// A run the sound widens cannot be written anew, or the sound is too long.
    Sound(SoundError),
    /// The reader gave something else than the sound it had found.
    Other(&'static str),
}

impl core::fmt::Display for ImportFault {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Output(OutputError::NoRoom { .. }) => f.write_str("the disk has no room left for the sound"),
            Self::Output(_) => f.write_str("the store refused the sound's samples"),
            Self::Runs(_) => f.write_str("the store refused the run of the sound"),
            Self::Sound(error) => error.fmt(f),
            Self::Other(what) => write!(f, "the reader of the sound file gave {what}"),
        }
    }
}

impl core::error::Error for ImportFault {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Output(error) => Some(error),
            Self::Runs(error) => Some(error),
            Self::Sound(error) => error.source(),
            Self::Other(_) => None,
        }
    }
}

impl From<OutputError> for ImportFault {
    fn from(error: OutputError) -> Self {
        Self::Output(error)
    }
}

impl From<SoundError> for ImportFault {
    fn from(error: SoundError) -> Self {
        Self::Sound(error)
    }
}

/// The import stopped for an [ImportFault], which the import itself keeps: whoever hears this asks it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Halted;

impl core::fmt::Display for Halted {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("the app does not take the sound")
    }
}

impl core::error::Error for Halted {}

/// What the writer of an import and the import itself know together.
#[derive(Debug, Default)]
pub(super) struct Shared {
    /// The samples written so far, each with every channel, of all runs.
    written: AtomicU64,
    fault: Mutex<Option<ImportFault>>,
}

impl Shared {
    /// Counts `samples` more.
    pub(super) fn wrote(&self, samples: Count<Sample, u64>) {
        self.written.fetch_add(samples.get(), Ordering::Relaxed);
    }

    pub(super) fn written(&self) -> Count<Sample, u64> {
        Count::new(self.written.load(Ordering::Relaxed))
    }

    /// Keeps `fault`, unless one came before.
    pub(super) fn halt(&self, fault: ImportFault) -> Halted {
        self.fault.lock().unwrap_or_else(PoisonError::into_inner).get_or_insert(fault);
        Halted
    }

    pub(super) fn take_fault(&self) -> Option<ImportFault> {
        self.fault.lock().unwrap_or_else(PoisonError::into_inner).take()
    }
}
