//! Script commands: the scripts of a project, their check, their runs and what a run printed (SCR-1).
//!
//! [ScriptsApi] is the `scripts` area of the command API root (`sw_api`). A script is a text: a program that calls
//! commands, an analysis (SCR-4) or a decoder (DEC-6). None starts by itself. A run acts as an actor of its own, of
//! kind tool, with the rights of whoever called [ScriptsApi::run]; each call it makes passes the same gate as theirs.
//!
//! An edit names the [ScriptRevision] it was made from, so two writers never overwrite each other.
#![cfg_attr(not(feature = "std"), no_std)]

mod check;
pub mod entries;
mod far;
mod run;
pub mod start;
mod text;

pub use check::*;
pub use entries::*;
pub use far::*;
pub use run::*;
pub use start::*;
pub use text::*;

use sw_api_types::{LimitError, LookupError, PATH_MAX};
use ww_api::prelude::*;
use ww_si::Index;
use ww_si::units::Line;

/// Commands that write, check and run the scripts of the caller's session.
#[ww_trait(local = "Scripts")]
pub trait ScriptsApi {
    /// The scripts of the project, by name.
    #[effect(read)]
    fn list() -> Result<MaxLen<RefVec<'i, ScriptInfo<'i>>, SCRIPTS_MAX>, ScriptsError>;

    /// A script with its text.
    #[effect(read)]
    fn get(script: ScriptId) -> Result<ScriptText<'i>, ScriptsError>;

    /// Adds a script to the project. It does not run.
    #[effect(edit)]
    fn create(script: NewScript<'i>) -> Result<ScriptId, ScriptsError>;

    /// Changes a script's text, made from the revision `base`; refused with `Changed` when another edit came first.
    /// A run that goes on keeps the text it started with.
    #[effect(edit)]
    fn edit(script: ScriptId, base: ScriptRevision, change: TextChange<'i>) -> Result<ScriptRevision, ScriptsError>;

    /// Gives a script another name.
    #[effect(edit)]
    fn rename(script: ScriptId, name: MaxLen<&'i str, SCRIPT_NAME_MAX>) -> Result<(), ScriptsError>;

    /// Takes a script out of the project; undo brings it back. Refused while it runs.
    #[effect(edit)]
    fn remove(script: ScriptId) -> Result<(), ScriptsError>;

    /// Checks a script without running it: its errors and warnings, and each command it calls with its effects.
    #[effect(read)]
    fn check(script: ScriptId) -> Result<CheckReport<'i>, ScriptsError>;

    /// Runs a script as an actor of its own with the caller's rights. An error the check finds refuses it, and so does
    /// a list of commands the person has not seen yet, with `Unseen`.
    #[effect(job)]
    fn run(spec: ScriptRunSpec) -> Result<ScriptRunId, ScriptsError>;

    /// The runs of this session, newest first: those that go on and the last that ended.
    #[effect(read)]
    fn runs() -> Result<MaxLen<RefVec<'i, ScriptRun<'i>>, RUNS_KEPT_MAX>, ScriptsError>;

    /// How a run goes, or how it ended.
    #[effect(read)]
    fn status(run: ScriptRunId) -> Result<ScriptRun<'i>, ScriptsError>;

    /// Ends a run at its next step and cancels what it waits for; a command already sent to a device finishes. Then
    /// its `on_end` runs. A run that ended stays as it is.
    #[effect(edit)]
    fn stop(run: ScriptRunId) -> Result<(), ScriptsError>;

    /// Holds a run before its next step, or lets a held one go on. The devices keep their state meanwhile.
    #[effect(edit)]
    fn pause(run: ScriptRunId, paused: bool) -> Result<(), ScriptsError>;

    /// A page of what a run printed, from the line `from`.
    #[effect(read)]
    fn output(run: ScriptRunId, from: Index<Line, u32>, limit: u16) -> Result<OutputPage<'i>, ScriptsError>;

    /// A run as it goes on: how it is now, then each line it prints and each change of it. It ends with the run.
    #[effect(read)]
    #[stream(ScriptRunEvent)]
    fn follow(run: ScriptRunId) -> Result<(), ScriptsError>;

    /// Takes `path` off what ended scripts left on, as the person wants it so. The device is not touched. One that is
    /// not listed is no error.
    #[effect(edit)]
    fn leave_on(path: MaxLen<&'i str, PATH_MAX>) -> Result<(), ScriptsError>;

    /// Lets the outputs of a run go on should the app or the PC die: their devices no longer set their own safe values. The
    /// app still sets the script's safe values when the script ends, hangs or fails. Only a person does this.
    #[effect(edit, unprotect)]
    fn leave_unguarded(run: ScriptRunId) -> Result<(), ScriptsError>;

    /// The scripts at places of the timeline, which play starts.
    ww_impl!(entries: EntriesApi);

    /// The script this PC plays on its start page.
    ww_impl!(start: StartApi);

    /// How full this PC's list of the script texts is that an agent on another PC wrote any of. Persons alone may call it.
    #[effect(read)]
    fn far_texts() -> Result<FarTextsInfo, ScriptsError>;

    /// Empties that list. Each text written so far then counts as the person's own: a run of it no longer asks before it
    /// reads a file outside the app's folders. Undo does not take that back. Persons alone may call it.
    #[effect(persist)]
    fn clear_far_texts() -> Result<(), ScriptsError>;
}

/// Why a script command was refused.
#[derive_shrink_wrap(
    borrowed,
    owned(feature = "std"),
    derive(Debug, Clone, Copy, PartialEq, Eq),
    ww_repr = unib32,
    display
)]
pub enum ScriptsError {
    /// {lookup}
    Lookup {
        /// What was not found.
        lookup: LookupError,
    },
    /// {limit}
    Limit {
        /// The limit passed.
        limit: LimitError,
    },
    /// No script has that id.
    UnknownScript,
    /// No run has that id.
    UnknownRun,
    /// Another script of the project has that name.
    NameTaken,
    /// The script changed since: read it again.
    Changed {
        /// Its revision now.
        now: ScriptRevision,
    },
    /// The text to replace is not in the script exactly once.
    NotOnce,
    /// The script runs: stop it first.
    Runs,
    /// The script has an error: `check` says which.
    Faulty {
        /// Where the first one is, when it has a place in the text.
        at: Option<TextPlace>,
    },
    /// The script calls commands the person has not seen yet: show `check`, then run it with `seen`.
    Unseen,
    /// Only a program is run: an analysis and a decoder run on the tracks they are given.
    NotAProgram,
    /// The script is from an older version of the app: bring it in with `data.bring_in_old` first.
    Old,
    /// The outputs of this run do not go on without a host: `guarded` of the run, or its output, says why.
    NotLeft,
}
ww_api::api_error!(ScriptsError);

/// `Scripts`, the area as an async trait that `sw_commands` implements.
#[cfg(feature = "local")]
mod local {
    wire_weaver::ww_codegen!(crate::ScriptsApi, local_trait = "Scripts");
}
#[cfg(feature = "local")]
pub use local::{Scripts, ScriptsDyn};
