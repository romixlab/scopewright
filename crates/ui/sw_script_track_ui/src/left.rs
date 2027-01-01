//! What the pieces of the scripts' lane and the panel leave for each other: what the person asked, and what the session said.

use crate::calls::Call;
use crate::needs::Missing;
use eventfull_timeline::widget::LaneAction;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use sw_api_types::{EntryRef, SessionTime, TrackId};
use sw_script_api::{ChecksOwned, EntriesReportOwned, EntryListOwned, ScriptEntryChangeOwned, ScriptEntryInfoOwned, ScriptId, ScriptRunId};

/// What the person asks of a script on the timeline, in the lane or a menu.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Ask {
    Run(EntryRef),
    Open(ScriptId),
    /// Change the first, read as the second.
    Change(EntryRef, EntryRef, ScriptEntryChangeOwned),
    Remove(EntryRef),
    /// Let play start the scripts, or none.
    Switch(bool),
    StopAll,
    /// Show the card.
    Show,
    /// Open the form of what this one waits for.
    Wait(EntryRef),
    /// Send this, chosen in the menu of a selected span or on what a piece draws.
    Send(Call),
    /// Bring this time into view, with the cursor on it.
    GoTo(SessionTime),
    /// Write what the checks found to a file.
    Report,
}

/// What the lane, which the timeline owns, and the panel share.
#[derive(Default)]
pub(crate) struct Left {
    pub(crate) list: Option<Arc<EntryListOwned>>,
    /// The checks and what each found last; `None` for a timeline without one.
    pub(crate) checks: Option<Arc<ChecksOwned>>,
    /// What the scripts do, once it was read.
    pub(crate) report: Option<Arc<EntriesReportOwned>>,
    /// Whether the person agreed to that, as it was read last.
    pub(crate) is_agreed: Option<bool>,
    /// The entries that wait for an item, each with the track it is of.
    pub(crate) waiting: Vec<(TrackId, EntryRef)>,
    /// The recorded tracks, as of when a menu opened last.
    pub(crate) recorded: Vec<(TrackId, String)>,
    /// A recording goes on.
    pub(crate) records: bool,
    pub(crate) ask: Option<Ask>,
    /// What a lane's menu offers of putting a script, while one may be open.
    pub(crate) offered: Vec<LaneAction>,
    /// Which scripts cannot be used now, and why.
    pub(crate) missing: Arc<Missing>,
    /// Why this app runs no script.
    pub(crate) no_scripts: Option<&'static str>,
    /// The run of the flag under the pointer.
    pub(crate) hovered: Option<ScriptRunId>,
    /// The last line of a run.
    pub(crate) output: Option<(ScriptRunId, String)>,
}

/// [Left], shared.
pub(crate) type Shared = Arc<Mutex<Left>>;

pub(crate) fn lock(left: &Shared) -> MutexGuard<'_, Left> {
    left.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The change of `entry` to `to`, as it was read.
pub(crate) fn change(entry: &ScriptEntryInfoOwned, to: ScriptEntryChangeOwned) -> Ask {
    Ask::Change(entry.entry, entry.version, to)
}
