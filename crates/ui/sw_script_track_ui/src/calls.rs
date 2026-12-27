//! What the person does with the scripts of a timeline, as commands of the session.

use crate::checks::{self, CheckKind};
use std::fmt;
use sw_api::Caller;
use sw_api_types::{EntryRef, SessionTime, TimeRange, TrackRef};
use sw_script_api::{
    CallListId, EntriesError, EntryPasses, EntryPlace, EntryRuns, EntryWays, EntryWhen, NewEntryOwned, ScriptEntryChangeOwned, ScriptId,
    ScriptUse, ScriptsError,
};
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::Millis;

/// When the script of a new entry runs: each time play meets it, forwards.
const WHEN_NEW: EntryWhen = EntryWhen {
    runs: EntryRuns::InPlay,
    ways: EntryWays::Forwards,
    passes: EntryPasses::Each,
};

/// A command on the scripts of the timeline.
#[derive(Clone, Debug, PartialEq)]
#[expect(dead_code, reason = "TODO(SCR-13): the menu of a selected span offers nothing yet")]
pub(crate) enum Call {
    /// Puts a script at a time.
    Put(ScriptId, SessionTime),
    /// Makes a program and puts it at a time.
    PutNew(SessionTime),
    /// Changes an entry read as the second.
    Change(EntryRef, EntryRef, ScriptEntryChangeOwned),
    Remove(EntryRef),
    /// Agrees to what the list says.
    Agree(CallListId),
    /// Lets play start the scripts, or none.
    Switch(bool),
    /// Runs the script of an entry now.
    Run(EntryRef),
    StopAll,
    /// Puts a script over a span.
    PutOver(TimeRange, ScriptId),
    /// Runs the scripts of a span on the bench, a step at most so late.
    Bench(TimeRange, Millis<u32>),
    /// Stops the bench run.
    StopBench,
    /// Runs the checks of the project, or those of a span.
    Verify(Option<TimeRange>),
    /// Puts a check on the stretch of a track.
    PutCheck(TrackRef, TimeRange, CheckKind),
    /// Presses Next on the caption.
    Next,
}

impl Call {
    /// What did not happen when it is refused.
    pub(crate) const fn refused(&self) -> &'static str {
        match self {
            Self::Put(..) | Self::PutNew(_) | Self::PutOver(..) => "The script was not put on the timeline",
            Self::Change(..) => "The script on the timeline did not change",
            Self::Remove(_) => "The script stays on the timeline",
            Self::Agree(_) => "The scripts will not run",
            Self::Switch(_) => "The scripts were not switched",
            Self::Run(_) => "The script did not run",
            Self::StopAll => "The scripts did not stop",
            Self::Bench(..) => "The bench run did not start",
            Self::StopBench => "The bench run did not stop",
            Self::Verify(_) => "The checks did not run",
            Self::PutCheck(..) => "The check was not put on the timeline",
            Self::Next => "The tour did not go on",
        }
    }
}

/// Why a command was refused.
#[derive(Debug)]
pub(crate) struct Refused {
    text: String,
    /// The person did not see what the scripts do by now.
    pub(crate) is_unseen: bool,
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

impl From<CallError<EntriesError>> for Refused {
    fn from(error: CallError<EntriesError>) -> Self {
        let is_unseen = matches!(error, CallError::Api(EntriesError::Unseen | EntriesError::Script { why: ScriptsError::Unseen }));
        Self { text: error.to_string(), is_unseen }
    }
}

impl Refused {
    const fn of(text: String) -> Self {
        Self { text, is_unseen: false }
    }
}

/// A command and what came of it.
pub(crate) struct Done {
    pub(crate) call: Call,
    /// The script to show in its tile: a new one.
    pub(crate) result: Result<Option<ScriptId>, Refused>,
}

/// Makes `call` over `api`.
pub(crate) async fn send(api: Caller, call: Call) -> Done {
    let result = made(api, call.clone()).await;
    Done { call, result }
}

async fn made(api: Caller, call: Call) -> Result<Option<ScriptId>, Refused> {
    let (cx, scripts) = (api.cx(), api.scripts());
    let entries = scripts.entries();
    match call {
        Call::Put(script, at) => return put(&api, script, (EntryPlace::Moment(at), WHEN_NEW)).await.map(|()| None),
        Call::PutNew(at) => return put_new(&api, at).await.map(Some),
        Call::Change(entry, base, change) => entries.change(&cx, entry, base, change).await.map(drop),
        Call::Remove(entry) => {
            let one = MaxLen::new(vec![entry]).expect("one entry is within the limit");
            entries.remove(&cx, one).await
        }
        Call::Agree(list) => entries.agree(&cx, list).await,
        Call::Switch(on) => entries.switch(&cx, on).await,
        Call::Run(entry) => entries.run(&cx, entry, None).await.map(drop),
        Call::StopAll | Call::StopBench => entries.stop_all(&cx).await,
        Call::PutOver(span, script) => return put(&api, script, (EntryPlace::Stretch(span), WHEN_NEW)).await.map(|()| None),
        Call::Bench(span, late_max) => entries.bench(&cx, span, late_max).await,
        Call::Verify(span) => entries.verify(&cx, span).await,
        Call::PutCheck(track, range, kind) => return put_check(&api, (track, range), kind).await.map(|()| None),
        Call::Next => return api.view().next(&cx).await.map(|()| None).map_err(|error| Refused::of(error.to_string())),
    }?;
    Ok(None)
}

/// Makes a program and puts it at the time `at`.
async fn put_new(api: &Caller, at: SessionTime) -> Result<ScriptId, Refused> {
    let script = sw_script_ui::create(api.clone(), ScriptUse::Program).await.map_err(Refused::of)?;
    put(api, script, (EntryPlace::Moment(at), WHEN_NEW)).await?;
    Ok(script)
}

/// Puts a check of `kind` on the stretch `range` of `track`.
async fn put_check(api: &Caller, (track, range): (TrackRef, TimeRange), kind: CheckKind) -> Result<(), Refused> {
    let script = checks::script_of(api, kind).await.map_err(Refused::of)?;
    let when = EntryWhen { runs: EntryRuns::AsCheck, ..WHEN_NEW };
    put(api, script, (EntryPlace::OnTrack { track, range }, when)).await
}

async fn put(api: &Caller, script: ScriptId, (place, when): (EntryPlace, EntryWhen)) -> Result<(), Refused> {
    let new = NewEntryOwned { place, script, when, settings: MaxLen::default() };
    api.scripts().entries().put(&api.cx(), new).await?;
    Ok(())
}
