//! `scripts.entries`: scripts tied to places of the timeline, which play starts (SCR-13).
//!
//! An entry on a time is a moment: its script starts when play crosses it. One on a span is a stretch: its script starts
//! when play enters it and is stopped when play leaves. Only playing starts one: a cursor put somewhere, a jump and an
//! opened project never do.
//!
//! A person sees what all entries do before their first play, as one list ([EntriesApi::check]), and agrees to it. The
//! agreement stays on this PC. An agent's play runs with the agent's own permissions.

#[cfg(feature = "std")]
use crate::ScriptErrorOwned;
use crate::{CallListId, MESSAGE_MAX, SCRIPT_NAME_MAX, ScriptError, ScriptId, ScriptRevision, ScriptRunId, ScriptsError, TextPlace};
use sw_api_types::{Effects, EntryRef, LimitError, PATH_MAX, SessionTime, TimeRange};
use ww_api::prelude::*;
use ww_si::units::{Entry, Item};
use ww_si::{Count, Millis};

/// Most entries in a project.
pub const ENTRIES_MAX: usize = 256;
/// Longest settings of an entry, in bytes of JSON.
pub const ENTRY_SETTINGS_MAX: usize = 512;
/// Most commands one report lists.
pub const ENTRY_CALLS_MAX: usize = 512;
/// Most scripts one report names: as many as a project holds.
pub const ENTRY_SCRIPTS_MAX: usize = 128;

/// Commands on the scripts that play starts.
#[ww_trait(local = "Entries")]
pub trait EntriesApi {
    /// The entries of the project by time, each with how it went last, and whether play starts them.
    #[effect(read)]
    fn list() -> Result<EntryList<'i>, EntriesError>;

    /// Puts a script at a time, or over a span, and returns the entry. The script is a program without an error.
    #[effect(edit)]
    fn put(entry: NewEntry<'i>) -> Result<EntryRef, EntriesError>;

    /// Changes an entry read as `base`, its [ScriptEntryInfo::version]; refused with `Changed` when another edit came first.
    /// Returns its version now.
    #[effect(edit)]
    fn change(entry: EntryRef, base: EntryRef, change: ScriptEntryChange<'i>) -> Result<EntryRef, EntriesError>;

    /// Takes entries out of the project, all or none; undo brings them back. Their scripts stay.
    #[effect(edit)]
    fn remove(entries: MaxLen<RefVec<'i, EntryRef>, ENTRIES_MAX>) -> Result<(), EntriesError>;

    /// What the scripts of all entries that are on would do, as one list, and whether the person agreed to it.
    #[effect(read)]
    fn check() -> Result<EntriesReport<'i>, EntriesError>;

    /// Agrees that play runs what the report `list` says, and switches the entries on. Refused with `Unseen` when the
    /// list is another by now. Persons alone may call it.
    #[effect(edit)]
    fn agree(list: CallListId) -> Result<(), EntriesError>;

    /// Lets play start the entries of the project, or none of them; not saved. Persons alone may call it. Entries that
    /// came with a project are off until the person agrees to them.
    #[effect(edit)]
    fn switch(on: bool) -> Result<(), EntriesError>;

    /// Runs the script of an entry now, wherever the playhead is. `seen` is the list of its commands the person saw, as
    /// in `scripts.run`.
    #[effect(job)]
    fn run(entry: EntryRef, seen: Option<CallListId>) -> Result<ScriptRunId, EntriesError>;

    /// Stops every run that an entry started. Their `on_end` runs.
    #[effect(edit)]
    fn stop_all() -> Result<(), EntriesError>;

    /// Runs the entries of `span` against the devices, at their distances from its start, while a new recording is made.
    /// It fails when a step is later than `late_max`.
    #[effect(job, actuate)]
    fn bench(span: TimeRange, late_max: Millis<u32>) -> Result<(), EntriesError>;

    /// Runs the checks of the project, or those within `span`.
    #[effect(job)]
    fn verify(span: Option<TimeRange>) -> Result<(), EntriesError>;

    /// For a script that an entry started: where it is, and how play met it. `None` for any other caller.
    #[effect(read)]
    fn here() -> Result<Option<EntryHere>, EntriesError>;
}

/// What starts the script of an entry.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum EntryRuns {
    /// Play that meets it.
    InPlay,
    /// The start of a recording; it ends with the recording.
    WhileRecording,
    /// A check of the recording, without playing.
    AsCheck,
}

/// Which ways play may meet an entry.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum EntryWays {
    /// Forwards only.
    Forwards,
    /// Backwards too.
    Both,
}

/// How often one play starts the script of an entry.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum EntryPasses {
    /// Each time it meets the entry, as at each pass of a loop.
    Each,
    /// Once, until play starts anew.
    Once,
}

/// Where an entry is.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum EntryPlace {
    /// At a time: a moment.
    Moment(SessionTime),
    /// Over a span: a stretch.
    Stretch(TimeRange),
}

/// When the script of an entry runs.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct EntryWhen {
    /// What starts it.
    pub runs: EntryRuns,
    /// Which ways play may meet it. One that drives a device runs forwards only.
    pub ways: EntryWays,
    /// How often one play starts it.
    pub passes: EntryPasses,
}

/// An entry to put.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct NewEntry<'i> {
    /// Where.
    pub place: EntryPlace,
    /// The script it starts.
    pub script: ScriptId,
    /// When it runs.
    pub when: EntryWhen,
    /// What a check is set to, as JSON; empty for none.
    pub settings: MaxLen<&'i str, ENTRY_SETTINGS_MAX>,
}

/// A change of an entry.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = u4)]
pub enum ScriptEntryChange<'i> {
    /// It goes there.
    Move(EntryPlace),
    /// It starts this script.
    Script(ScriptId),
    /// It runs then.
    When(EntryWhen),
    /// It starts, or does not.
    Switch(bool),
    /// It is set to this JSON.
    Settings(MaxLen<&'i str, ENTRY_SETTINGS_MAX>),
}

/// Whether play starts the entries of a project.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum EntriesSwitch {
    /// It does, once the person agreed to what they do.
    On,
    /// The person switched them off.
    Off,
    /// They came with the project, and the person did not agree to them yet.
    Foreign,
    /// Entries started more often than a person can mean, as by a script that jumps back before itself.
    Circling {
        /// The entry that started last.
        entry: EntryRef,
    },
}

/// The entries of a project.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct EntryList<'i> {
    /// Whether play starts them.
    pub switch: EntriesSwitch,
    /// The entries by time; those without a place on the timeline last.
    pub entries: MaxLen<RefVec<'i, ScriptEntryInfo<'i>>, ENTRIES_MAX>,
    /// Whether the project holds more than [ENTRIES_MAX]; those do not start.
    pub more: bool,
}

/// An entry and how it went last.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ScriptEntryInfo<'i> {
    /// Its id.
    pub entry: EntryRef,
    /// Names its state: the edit that made it.
    pub version: EntryRef,
    /// Where it is; `None` when what it sits on is not on the timeline.
    pub place: Option<EntryPlace>,
    /// The script it starts.
    pub script: ScriptId,
    /// The script's name; `None` when it is gone from the project.
    pub name: Option<MaxLen<&'i str, SCRIPT_NAME_MAX>>,
    /// When it runs.
    pub when: EntryWhen,
    /// Whether it starts at all.
    pub is_on: bool,
    /// What a check is set to, as JSON.
    pub settings: MaxLen<&'i str, ENTRY_SETTINGS_MAX>,
    /// How it went last; not saved.
    pub state: ScriptEntryState<'i>,
    /// How much later than planned it started last.
    pub late: Option<Millis<u32>>,
}

/// How an entry went last.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = u4)]
pub enum ScriptEntryState<'i> {
    /// Nothing started it yet.
    Idle,
    /// It is due and waits for a place among the runs.
    Waiting,
    /// Its script runs.
    Running(ScriptRunId),
    /// Its script ran to its end.
    Ran(ScriptRunId),
    /// Its script was stopped.
    Stopped(ScriptRunId),
    /// An error ended its script.
    Failed {
        /// Its run.
        run: ScriptRunId,
        /// Which error.
        error: ScriptError<'i>,
    },
    /// Play met it and did not start it.
    Skipped(EntrySkipped),
    /// It was to start, and could not.
    Refused {
        /// Why.
        why: MaxLen<&'i str, MESSAGE_MAX>,
    },
}

/// Why play did not start an entry it met.
#[derive_shrink_wrap(
    borrowed,
    owned(feature = "std"),
    derive(Debug, Clone, Copy, PartialEq, Eq),
    ww_repr = u4,
    display
)]
pub enum EntrySkipped {
    /// It drives a device, and runs only forwards at 1x.
    DrivesADevice,
    /// It changed and waits for the person's yes.
    Changed,
    /// Its script is gone from the project.
    ScriptGone,
    /// It is over a span, and this version starts only entries at a time.
    Stretch,
}

/// What the scripts of all entries that are on would do.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct EntriesReport<'i> {
    /// Names this report, for the person who agrees to it.
    pub list: CallListId,
    /// Whether the person agreed to it, here on this PC.
    pub is_agreed: bool,
    /// The scripts, by name.
    pub scripts: MaxLen<RefVec<'i, EntryScript<'i>>, ENTRY_SCRIPTS_MAX>,
    /// The commands they call that do more than read, each once per script.
    pub calls: MaxLen<RefVec<'i, EntryCall<'i>>, ENTRY_CALLS_MAX>,
    /// Whether there are more commands than the report holds.
    pub more: bool,
}

/// A script that entries start.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct EntryScript<'i> {
    /// The script.
    pub script: ScriptId,
    /// Its name.
    pub name: MaxLen<&'i str, SCRIPT_NAME_MAX>,
    /// The revision checked.
    pub revision: ScriptRevision,
    /// How many entries that are on start it.
    pub entries: Count<Entry, u32>,
    /// Its first error: it does not start.
    pub error: Option<ScriptError<'i>>,
}

/// A command that the script of an entry calls.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct EntryCall<'i> {
    /// The script.
    pub script: ScriptId,
    /// Where it calls it first.
    pub at: TextPlace,
    /// How often its text calls it.
    pub count: Count<Item, u32>,
    /// The command's path; `None` when the text does not name it: such a call asks when it is made.
    pub path: Option<MaxLen<&'i str, PATH_MAX>>,
    /// Its effects.
    pub effects: Effects,
}

/// How play met the entry whose script asks.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct EntryHere {
    /// The entry.
    pub entry: EntryRef,
    /// Its place on the timeline.
    pub place: EntryPlace,
    /// When it was to start, in the session's time as it is now.
    pub planned: SessionTime,
    /// When it started.
    pub started: SessionTime,
    /// How fast play went, in times real time; negative backwards.
    pub speed: i8,
}

/// Why a command on entries was refused.
#[derive_shrink_wrap(
    borrowed,
    owned(feature = "std"),
    derive(Debug, Clone, Copy, PartialEq, Eq),
    ww_repr = unib32,
    display
)]
pub enum EntriesError {
    /// {why}
    Script {
        /// What was wrong with the script.
        why: ScriptsError,
    },
    /// {limit}
    Limit {
        /// The limit passed.
        limit: LimitError,
    },
    /// No entry has that id.
    UnknownEntry,
    /// The entry changed since: read it again.
    Changed {
        /// Its version now.
        now: EntryRef,
    },
    /// The entries do something else by now: show `check` again.
    Unseen,
    /// The span ends before it starts, or is empty.
    NoSpan,
    /// The settings are no JSON.
    NotJson,
}
ww_api::api_error!(EntriesError);

/// `Entries`, the level as an async trait, generated with the area's.
#[cfg(feature = "local")]
pub use crate::local::{Entries, EntriesDyn};
