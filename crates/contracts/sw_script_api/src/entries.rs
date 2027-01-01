//! `scripts.entries`: scripts tied to places of the timeline, which play starts (SCR-13).
//!
//! An entry on a time is a moment: its script starts when play crosses it. One on a span is a stretch: its script starts
//! when play enters it and is stopped when play leaves. One on a track is a check, which reads and is not played. Only
//! playing starts an entry: a cursor put somewhere, a jump and an opened project never do.
//!
//! A person sees what all entries do before their first play, as one list ([EntriesApi::check]), and agrees to it. The
//! agreement stays on this PC. An agent's play runs with the agent's own permissions.

#[cfg(feature = "std")]
use crate::ScriptErrorOwned;
use crate::{CallListId, MESSAGE_MAX, SCRIPT_NAME_MAX, ScriptError, ScriptId, ScriptRevision, ScriptRunId, ScriptsError, TextPlace};
use sw_api_types::{Effects, EntryRef, LimitError, PATH_MAX, RunId, SessionTime, TimeRange, TrackRef};
use ww_api::prelude::*;
use ww_si::units::{Entry, Item};
use ww_si::{Count, Millis, Nanos};

/// Most entries in a project.
pub const ENTRIES_MAX: usize = 256;
/// Longest settings of an entry, in bytes of JSON.
pub const ENTRY_SETTINGS_MAX: usize = 512;
/// Most commands one report lists.
pub const ENTRY_CALLS_MAX: usize = 512;
/// Most scripts one report names: as many as a project holds.
pub const ENTRY_SCRIPTS_MAX: usize = 128;
/// Longest value or limit a check names, in bytes, its unit included.
pub const CHECK_WORD_MAX: usize = 32;
/// Longest name of the lane of an analysis that a check reads, in bytes.
pub const CHECK_LANE_NAME_MAX: usize = 128;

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

    /// How the last bench run went, or goes; `None` before the first of this run of the app.
    #[effect(read)]
    fn bench_report() -> Result<Option<BenchReport<'i>>, EntriesError>;

    /// The checks of the project and what each found last.
    #[effect(read)]
    fn checks() -> Result<Checks<'i>, EntriesError>;

    /// For a script that a recording started: whether it may act on what it found now. False past the limit of its entry,
    /// which counts as left out. Ask it before each marker, notice or stop.
    #[effect(edit)]
    fn fire() -> Result<bool, EntriesError>;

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
    /// An item of a recording that matches (SCR-15). The entry's settings name the track and the condition as JSON, such as
    /// `{"track": 7, "filter": "id == 0x80"}`: the filter is one that `session.lane_filters.set` takes. The item's time is the
    /// place that `here` tells the script. With [EntryPasses::Once] it starts once in a recording, with [EntryPasses::Each] at
    /// most `per_minute` times a minute, 10 where the settings do not say.
    OnItem,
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
    /// Once, until play starts anew, or in a recording.
    Once,
}

/// Where an entry is.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum EntryPlace {
    /// At a time: a moment.
    Moment(SessionTime),
    /// Over a span: a stretch.
    Stretch(TimeRange),
    /// On the stretch of a track: a check of it.
    OnTrack {
        /// The track.
        track: TrackRef,
        /// The stretch.
        range: TimeRange,
    },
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
    /// What a check is set to, or what an entry waits for, as JSON; empty for none.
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
    /// Its script was told to stop and cleans up.
    Ending(ScriptRunId),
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
    /// A recording started its script, which waits for what it looks for.
    Armed {
        /// How often it acted.
        fired: Count<Item, u32>,
        /// How often it was not let act: past its limit in a minute.
        left_out: Count<Item, u32>,
        /// How far what it read last lies behind the newest.
        behind: Millis<u32>,
    },
    /// The last recording had it wait for an item that matches, and start its script then.
    Watching {
        /// Whether that recording goes on. Else this is how it went.
        is_on: bool,
        /// How often it started its script.
        fired: Count<Item, u32>,
        /// How many matches did not start it: past its limit, or while too many waited for its script to end.
        left_out: Count<Item, u32>,
        /// How far what it judged last lies behind the newest.
        behind: Millis<u32>,
        /// How many items memory dropped before they were judged.
        missed: Count<Item, u64>,
        /// Why it judges nothing now, or not all.
        trouble: Option<MaxLen<&'i str, MESSAGE_MAX>>,
    },
}

/// How a bench run goes, or went.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct BenchReport<'i> {
    /// The span whose entries it runs.
    pub span: TimeRange,
    /// How late a step may start.
    pub late_max: Millis<u32>,
    /// How it goes, or how it ended.
    pub state: BenchState<'i>,
    /// The new recording; `None` when it did not start.
    pub run: Option<RunId>,
    /// Its steps, in their order.
    pub steps: MaxLen<RefVec<'i, BenchStep<'i>>, ENTRIES_MAX>,
}

/// How a bench run goes, or how it ended.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = u4)]
pub enum BenchState<'i> {
    /// It goes on.
    Running,
    /// Each step started in time and ran without an error.
    Passed,
    /// A step was later than allowed.
    Late {
        /// The step's entry.
        entry: EntryRef,
    },
    /// Something else ended it.
    Failed {
        /// What.
        why: MaxLen<&'i str, MESSAGE_MAX>,
    },
    /// Somebody stopped it.
    Stopped,
}

/// A step of a bench run: the start of one entry.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct BenchStep<'i> {
    /// The entry.
    pub entry: EntryRef,
    /// Its script's name.
    pub name: MaxLen<&'i str, SCRIPT_NAME_MAX>,
    /// When it was to start, from the start of the span.
    pub planned: Nanos<i64>,
    /// How much later than that it started; `None` for one not sent.
    pub late: Option<Nanos<i64>>,
    /// How its script went.
    pub state: ScriptEntryState<'i>,
}

/// The checks of a project and what each found last.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct Checks<'i> {
    /// The checks by time.
    pub checks: MaxLen<RefVec<'i, CheckResult<'i>>, ENTRIES_MAX>,
    /// How many still run.
    pub running: Count<Entry, u32>,
}

/// What a check found last.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct CheckResult<'i> {
    /// Its entry.
    pub entry: EntryRef,
    /// Its script's name.
    pub name: MaxLen<&'i str, SCRIPT_NAME_MAX>,
    /// The track it checks.
    pub track: TrackRef,
    /// The stretch of it.
    pub range: TimeRange,
    /// What it found.
    pub found: CheckFound<'i>,
    /// The data, the script or the settings changed since: it says nothing of what is there now.
    pub is_stale: bool,
    /// The lane of an analysis it reads; `None` for a check on what was recorded.
    pub lane: Option<CheckLane<'i>>,
}

/// The lane of an analysis that a check reads.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct CheckLane<'i> {
    /// What the lane is called now, with its settings in words: "Rate, per 1 s"; as it was called last once it is gone.
    pub name: MaxLen<&'i str, CHECK_LANE_NAME_MAX>,
    /// How it stands to what the check was put on.
    pub state: CheckLaneState<'i>,
}

/// How the lane a check reads stands to what the check was put on.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = u4)]
pub enum CheckLaneState<'i> {
    /// It is computed as it was then.
    AsPut,
    /// It is computed with other settings since.
    Changed {
        /// What it was called then.
        was: MaxLen<&'i str, CHECK_LANE_NAME_MAX>,
    },
    /// It is not in the project now, so the check cannot run; undo, or the same analysis again, brings both back.
    Gone,
}

/// What a check found.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = u4)]
pub enum CheckFound<'i> {
    /// It did not run.
    NotRun {
        /// Why.
        why: NotRunWhy,
    },
    /// It runs.
    Running,
    /// All of the stretch is as it should be.
    Ok,
    /// Some of it is not.
    Bad {
        /// How many places are not.
        count: Count<Item, u64>,
        /// The first of them.
        first: SessionTime,
        /// The value there, with its unit.
        value: MaxLen<&'i str, CHECK_WORD_MAX>,
        /// The limit it broke, with its unit.
        limit: MaxLen<&'i str, CHECK_WORD_MAX>,
    },
    /// The stretch holds no data: that is no pass.
    Nothing,
    /// An error ended its script.
    Error(ScriptError<'i>),
}

/// Why a check has no result.
#[derive_shrink_wrap(
    borrowed,
    owned(feature = "std"),
    derive(Debug, Clone, Copy, PartialEq, Eq),
    ww_repr = u4
)]
pub enum NotRunWhy {
    /// Nobody asked for it since the project was opened.
    NotAsked,
    /// It is switched off.
    Off,
    /// It was stopped before its end.
    Stopped,
    /// It was started, and no result of it is there: its run left none, or that was removed.
    NoResult,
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

/// How play met the entry whose script asks, and how the timeline plays now.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct EntryHere {
    /// The entry.
    pub entry: EntryRef,
    /// Its place on the timeline as the script started.
    pub place: EntryPlace,
    /// When it was to start, on the session's clock.
    pub planned: SessionTime,
    /// When it started, on the session's clock.
    pub started: SessionTime,
    /// How fast play went as it started, in times real time; negative backwards.
    pub started_speed: i8,
    /// Where the playhead stands on the timeline now, at rest too.
    pub playhead: SessionTime,
    /// Whether the timeline plays now.
    pub is_playing: bool,
    /// How fast it plays now, in times real time; negative backwards, 0 at rest.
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
    /// A bench run goes on already.
    BenchRuns,
    /// A device the scripts of the span drive is not there.
    NoDevice,
    /// The project records already, and a bench run makes a recording of its own.
    AlreadyRecords,
}
ww_api::api_error!(EntriesError);

/// `Entries`, the level as an async trait, generated with the area's.
#[cfg(feature = "local")]
pub use crate::local::{Entries, EntriesDyn};
