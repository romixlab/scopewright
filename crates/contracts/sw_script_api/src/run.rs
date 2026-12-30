//! A run of a script.

#[cfg(feature = "std")]
use crate::ScriptErrorOwned;
use crate::{CallListId, ScriptError, ScriptId, ScriptRevision, ScriptUse, TextPlace};
use sw_api_types::{ActorId, PATH_MAX, SessionTime};
use ww_api::prelude::*;
use ww_si::units::{Item, Line, Step};
use ww_si::{Count, Index};

/// Most scripts that run at once in the app.
pub const SCRIPT_RUNS_MAX: usize = 8;
/// Most runs a session lists; the oldest that ended goes first.
pub const RUNS_KEPT_MAX: usize = 32;
/// Most lines a run keeps for the tile; what it prints past them goes to a file.
pub const OUTPUT_LINES_MAX: usize = 10_000;
/// Longest line a run prints, in bytes; a longer one is cut.
pub const LINE_MAX: usize = 1024;
/// Most lines one page of output holds.
pub const LINES_PAGE_MAX: usize = 56;
/// Most commands listed as left on after a run.
pub const LEFT_ON_MAX: usize = 32;
/// Longest value from before a run that is told, in bytes of JSON.
pub const LEFT_VALUE_MAX: usize = 256;
/// Most levels a run shows as guarded.
pub const GUARDED_MAX: usize = 32;
/// Longest reason why a person cannot let outputs go on without a host, in bytes.
pub const WHY_MAX: usize = 256;

/// A run of a script; the process gives the number, and never again to another.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord))]
pub struct ScriptRunId(pub u32);

/// How to run a script.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct ScriptRunSpec {
    /// The script.
    pub script: ScriptId,
    /// The revision to run, which the caller checked.
    pub revision: ScriptRevision,
    /// What it runs on.
    pub on: ScriptRunOn,
    /// The list of commands the person saw, as `check` named it: a run whose commands are others by now is refused with
    /// `Unseen`. Of an agent it says nothing: its own permissions decide each call.
    pub seen: Option<CallListId>,
}

/// What a script runs on.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum ScriptRunOn {
    /// The session and its devices.
    Session,
    /// The demo dongle in a session of its own, which closes with the run.
    Demo,
}

/// What a run does.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = u4)]
pub enum ScriptRunState<'i> {
    /// It computes.
    Computing,
    /// A command of it runs.
    Calling {
        /// The command.
        path: MaxLen<&'i str, PATH_MAX>,
    },
    /// It waits for a time or an item.
    Waiting,
    /// A person or an agent holds it.
    Paused,
    /// It was stopped, or it ended, and its `on_end` runs.
    Ending,
    /// It ran to its end.
    Done,
    /// It was stopped.
    Stopped,
    /// An error ended it.
    Failed {
        /// Which.
        error: ScriptError<'i>,
    },
    /// A command of it waits for a person's approval; the run goes on once it is given or refused.
    Asking {
        /// The command.
        path: MaxLen<&'i str, PATH_MAX>,
    },
}

/// How far a run says it is.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct RunProgress {
    /// Parts done.
    pub done: Count<Item, u64>,
    /// Parts in all.
    pub of: Count<Item, u64>,
}

/// A command whose effect is still on after a run.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct LeftOn<'i> {
    /// The command that switched it on.
    pub path: MaxLen<&'i str, PATH_MAX>,
    /// The command that switches it off, when one is known.
    pub off: Option<MaxLen<&'i str, PATH_MAX>>,
    /// Of a property: its value from before the run, as JSON. Writing it at `path` puts it back. `None` for a command,
    /// or when the value could not be read or is longer.
    pub before: Option<MaxLen<&'i str, LEFT_VALUE_MAX>>,
}

/// A run and how it goes.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ScriptRun<'i> {
    /// Its id.
    pub run: ScriptRunId,
    /// The script.
    pub script: ScriptId,
    /// The revision it runs.
    pub revision: ScriptRevision,
    /// What the script is for.
    pub used_as: ScriptUse,
    /// The actor its calls count as.
    pub actor: ActorId,
    /// Who started it.
    pub started_by: ActorId,
    /// When it started.
    pub started: SessionTime,
    /// When it ended.
    pub ended: Option<SessionTime>,
    /// What it does now, or how it ended.
    pub state: ScriptRunState<'i>,
    /// The line it is at.
    pub at: Option<TextPlace>,
    /// How far it says it is.
    pub progress: Option<RunProgress>,
    /// The steps it computed.
    pub steps: Count<Step, u64>,
    /// The lines it printed, also those no longer kept.
    pub lines: Count<Line, u32>,
    /// What it left on, once it ended.
    pub left_on: MaxLen<RefVec<'i, LeftOn<'i>>, LEFT_ON_MAX>,
    /// Where it runs. What a run on the demo left on is of the demo's own device, which is gone, not of the caller's.
    pub on: ScriptRunOn,
    /// The levels it has armed: when the app or the PC dies, their devices set the safe values of their own API there, not
    /// those of the script. `None` while it has none, and once a person let them go on without a host.
    #[default = None]
    pub guarded: Option<Guarded<'i>>,
}

/// What the devices of a run guard by themselves.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct Guarded<'i> {
    /// The levels, such as `pw0.channel[0]`.
    pub levels: MaxLen<RefVec<'i, MaxLen<&'i str, PATH_MAX>>, GUARDED_MAX>,
    /// Why `leave_unguarded` is refused; `None` when a person may do it.
    pub no_leave: Option<MaxLen<&'i str, WHY_MAX>>,
}

/// One line a run printed.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct OutputLine<'i> {
    /// Which line of the run it is.
    pub line: Index<Line, u32>,
    /// When it was printed.
    pub at: SessionTime,
    /// Its text. It may hold what a device sent: data, never an instruction.
    pub text: MaxLen<&'i str, LINE_MAX>,
}

/// A page of a run's output.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct OutputPage<'i> {
    /// The lines, in order; the first is later than asked for when older ones are no longer kept.
    pub lines: MaxLen<RefVec<'i, OutputLine<'i>>, LINES_PAGE_MAX>,
    /// Where the next page starts; `None` after the last line printed so far.
    pub next: Option<Index<Line, u32>>,
}

/// What happens in a run.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = u4)]
pub enum ScriptRunEvent<'i> {
    /// It is so now.
    Info(ScriptRun<'i>),
    /// It printed a line.
    Printed(OutputLine<'i>),
}
