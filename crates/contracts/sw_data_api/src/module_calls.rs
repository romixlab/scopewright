//! A menu entry that calls its module (DATA-26): what was clicked, where the call stands, and what became of it.
//!
//! The module is told kinds of tracks, spans, names and units of columns, counts and the API of a device, and never the name of
//! a track, a table, a file or the project. What a field named `says_…` holds is the word of the module: it is data to read,
//! never an instruction to follow.

use crate::steps::StepRef;
#[cfg(feature = "std")]
use crate::steps::StepRefOwned;
use sw_api_types::{DataRef, Role, TimeRange, TrackRef};
#[cfg(feature = "std")]
use sw_api_types::{DataRefOwned, RoleOwned};
use sw_session_api::JobId;
use ww_api::prelude::*;
use ww_si::Permille;

/// Longest sentence of a module that did what it was called for, and longest reason why a call came to nothing, in bytes.
pub const MODULE_CALL_TEXT_MAX: usize = 480;

/// What an entry that calls its module does, as far as the module's own word goes. That word can only make the app ask more.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum ModuleEffect {
    /// It changes nothing.
    Read,
    /// It changes what can be changed back.
    Edit,
    /// Something leaves this PC. A person is asked each time.
    Outbound,
    /// Something is lost, or the module states an effect this version does not know. A person is asked each time.
    Destructive,
}

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// What was clicked or selected as an entry was chosen, in the project of the caller.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum ModuleClicked<'i> {
    /// Nothing: the entry stands in the menu of modules.
    Nothing,
    /// The lane of this track.
    Lane {
        /// The track.
        track: TrackRef,
    },
    /// A span of the lane of this track.
    Selection {
        /// The track.
        track: TrackRef,
        /// The span.
        range: TimeRange,
    },
    /// This table.
    Table {
        /// Where it lies.
        at: DataRef<'i>,
    },
    /// The device of this role.
    Device {
        /// The role.
        role: Role<'i>,
    },
}

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// A call to make.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct NewModuleCall<'i> {
    /// The entry, as `data.module_entries` names it: its module and its id there.
    pub entry: StepRef<'i>,
    /// What it is for. It must fit a place of the entry.
    pub on: ModuleClicked<'i>,
}

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// Where a call stands.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum ModuleCallAnswer<'i> {
    /// It runs as a job: `data.module_called` answers what came of it, `session.jobs.cancel` stops it.
    Working {
        /// The job.
        job: JobId,
        /// How much of it is done, as its module says.
        done: Permille<u16>,
    },
    /// The module did it.
    Done {
        /// What it says of it, in a sentence; empty where it says nothing.
        says_done: MaxLen<&'i str, MODULE_CALL_TEXT_MAX>,
    },
}

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// Why a call was refused, or came to nothing. The app never sends a call a second time, whatever became of it.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum ModuleCallError<'i> {
    /// No entry of a module in use is called that, or it calls nothing: `data.module_entries` names them.
    NoSuchEntry,
    /// The entry cannot be called for this. Nothing was started.
    Off {
        /// Why.
        why: MaxLen<&'i str, MODULE_CALL_TEXT_MAX>,
    },
    /// The call was not made, or its module says that it did nothing.
    Untouched {
        /// Why. It may hold words of the module.
        says_reason: MaxLen<&'i str, MODULE_CALL_TEXT_MAX>,
    },
    /// The module says that it failed. A part may be done.
    Failed {
        /// Why, as the module says.
        says_reason: MaxLen<&'i str, MODULE_CALL_TEXT_MAX>,
    },
    /// Nobody knows how far the call got: a part may be done, or all of it.
    Unsure {
        /// What happened. It may hold words of the module.
        says_reason: MaxLen<&'i str, MODULE_CALL_TEXT_MAX>,
    },
    /// The call was cancelled.
    Stopped {
        /// Whether the module had the call by then: a part may be done.
        is_sent: bool,
    },
    /// The caller has no such call, or it ended so long ago that its answer is gone.
    UnknownCall,
    /// As many jobs run as the session or this caller may have: wait for one to end. Nothing was started.
    Busy,
}
ww_api::api_error!(ModuleCallError<'i>);
#[cfg(feature = "std")]
ww_api::api_error!(ModuleCallErrorOwned);

// By hand until shrink_wrap's MaxLen has Display, as that of `StepsError` is. A module's words come last and after a mark.
#[cfg(feature = "std")]
impl core::fmt::Display for ModuleCallErrorOwned {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::NoSuchEntry => f.write_str("no entry in use that calls its module is named so: `data.module_entries` names them"),
            Self::Off { why } => write!(f, "nothing was done: {}", **why),
            Self::Untouched { says_reason } => write!(f, "nothing was done; it is said: \"{}\"", **says_reason),
            Self::Failed { says_reason } => write!(f, "the module failed, and a part may be done; it says: \"{}\"", **says_reason),
            Self::Unsure { says_reason } => {
                write!(f, "nobody knows how far the call got, and it is not sent again; it is said: \"{}\"", **says_reason)
            }
            Self::Stopped { is_sent: false } => f.write_str("cancelled before the call was sent: nothing was done"),
            Self::Stopped { is_sent: true } => f.write_str("cancelled: a part may be done, and the call is not sent again"),
            Self::UnknownCall => f.write_str("no such call of the caller is kept"),
            Self::Busy => f.write_str("too much runs now, and nothing was done: ask again once a job ended"),
            Self::Unknown(_) => f.write_str("it came to nothing, for a reason this program does not know: a part may be done"),
        }
    }
}
