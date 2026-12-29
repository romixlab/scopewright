//! Why a tape could not be opened, changed or written.

use crate::buses::BusError;
use crate::who::WhoError;
use sw_capture::CaptureError;
use ww_si::Count;
use ww_si::units::Byte;

/// A tape could not be opened, or an act not written on it.
#[derive(Debug)]
pub enum TapeError {
    /// No such tape or run in the session.
    Unknown,
    /// The session holds [crate::TAPES_MAX] tapes.
    TooMany {
        /// The most tapes allowed.
        max: usize,
    },
    /// As many runs of made tracks are open as may be (SCR-1).
    TooManyOpen {
        /// The most runs allowed.
        max: usize,
    },
    /// The tape holds [RUNS_MAX](crate::RUNS_MAX) runs.
    Full {
        /// The most runs allowed.
        max: usize,
    },
    /// A track named shares its run with tracks not named: a run moves whole.
    PartOfRun,
    /// The store refused the tape's run.
    Capture(CaptureError),
    /// A call could not be written on its track.
    Track(TrackError),
    /// A recording runs, so the tapes' runs cannot close.
    Recording,
    /// Nothing records, so no stream can join a recording.
    NotRecording,
    /// The tape does not encode as the project's item.
    Encode(ww_api::shrink_wrap::Error),
    /// The project has no id left for a new item.
    ItemIds,
    /// Another project opened while a file was written into the session's store.
    Moved,
    /// The run stands where it was made: a recording, or a file opened before a file's run had a clock of its own.
    Unmovable,
}

impl core::fmt::Display for TapeError {
    // spirit-level: allow(function-complexity) expires=2027-06-30 one message per variant, a split would scatter them
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            TapeError::Unknown => f.write_str("no such tape or run in the session"),
            TapeError::TooMany { max } => write!(f, "the session holds {max} tapes, the most it may"),
            TapeError::TooManyOpen { max } => write!(f, "{max} runs of made tracks are open, the most there may be"),
            TapeError::Full { max } => write!(f, "the tape holds {max} runs, the most it may"),
            TapeError::PartOfRun => f.write_str("a track shares its run with tracks not named; a run moves whole"),
            TapeError::Capture(_) => f.write_str("the store refused the tape"),
            TapeError::Track(error) => error.fmt(f),
            TapeError::Recording => f.write_str("a recording runs"),
            TapeError::NotRecording => f.write_str("nothing records"),
            TapeError::Encode(_) => f.write_str("the tape does not encode as the project's item"),
            TapeError::ItemIds => f.write_str("the project has no id left for a new item"),
            TapeError::Moved => f.write_str("another project opened while the file was written"),
            TapeError::Unmovable => f.write_str("the run stands where it was made and cannot move"),
        }
    }
}

impl core::error::Error for TapeError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            TapeError::Unknown
            | TapeError::TooMany { .. }
            | TapeError::TooManyOpen { .. }
            | TapeError::Full { .. }
            | TapeError::PartOfRun
            | TapeError::Recording
            | TapeError::NotRecording
            | TapeError::ItemIds
            | TapeError::Moved
            | TapeError::Unmovable => None,
            TapeError::Capture(e) => Some(e),
            TapeError::Track(e) => e.source(),
            TapeError::Encode(e) => Some(e),
        }
    }
}

/// A call could not be written on its track of a run.
#[derive(Debug)]
pub enum TrackError {
    /// An act could not be written on the Who track.
    Who(WhoError),
    /// An I2C transaction could not be written on its bus's track.
    Bus(BusError),
}

impl core::fmt::Display for TrackError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            TrackError::Who(_) => "the act could not be written on the Who track",
            TrackError::Bus(_) => "the I2C transaction could not be written on its bus's track",
        })
    }
}

impl core::error::Error for TrackError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            TrackError::Who(e) => Some(e),
            TrackError::Bus(e) => Some(e),
        }
    }
}

/// What agents, scripts and analyses each added to a session.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Used {
    pub(crate) agents: Count<Byte, u64>,
    pub(crate) scripts: Count<Byte, u64>,
    pub(crate) analyses: Count<Byte, u64>,
}

impl core::fmt::Display for Used {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "agents {}, scripts {}, analyses {}", mib(self.agents), mib(self.scripts), mib(self.analyses))
    }
}

/// Scripts and agents added what they may to the session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AddedFull {
    /// How much they may add.
    pub max: Count<Byte, u64>,
    /// What each of them holds of it.
    pub(crate) used: Used,
    /// The limit is a part of the RAM limit, as the session drops its oldest data.
    pub(crate) is_of_memory: bool,
}

impl core::fmt::Display for AddedFull {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "agents, scripts and analyses may add no more to this session: {} of {} used. ",
            self.used,
            mib(self.max)
        )?;
        f.write_str(if self.is_of_memory {
            "Save the project or spill it to disk, or raise the setting session.memory_max for the next session"
        } else {
            "Raise the setting session.added_max"
        })
    }
}

impl core::error::Error for AddedFull {}

/// `bytes` in MiB, as a message tells them.
pub(crate) fn mib(bytes: Count<Byte, u64>) -> String {
    format!("{:.1} MiB", bytes.get() as f64 / f64::from(1_u32 << 20))
}
