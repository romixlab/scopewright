//! What the person does with the scripts of a timeline, as commands of the session.

use crate::shipped::{self, Act, CheckKind};
use std::fmt;
use sw_api::Caller;
use sw_api_types::{EntryRef, SessionTime, TimeRange, TrackRef};
use sw_script_api::{
    CallListId, ENTRY_SETTINGS_MAX, EntriesError, EntryPasses, EntryPlace, EntryRuns, EntryWays, EntryWhen, NewEntryOwned,
    ScriptEntryChangeOwned, ScriptEntryInfoOwned, ScriptId, ScriptUse, ScriptsError,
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

/// What a person chose of the submenu that puts a script.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Put {
    Script(ScriptId),
    New,
}

/// A command on the scripts of the timeline.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Call {
    /// Puts a script, or a new one, at a time.
    Put(Put, SessionTime),
    /// Changes an entry read as the second.
    Change(EntryRef, EntryRef, ScriptEntryChangeOwned),
    Remove(EntryRef),
    /// Has a script wait for an item.
    Wait(Box<WaitCall>),
    /// Agrees to what the list says.
    Agree(CallListId),
    /// Lets play start the scripts, or none.
    Switch(bool),
    /// Runs the script of an entry now.
    Run(EntryRef),
    StopAll,
    /// Does something with a span.
    Span(SpanCall),
    /// Does something with a tour that moves the view.
    Tour(TourCall),
}

/// A script that is to wait for an item (SCR-15).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct WaitCall {
    /// The entry that changes; `None` puts a new one.
    pub(crate) entry: Option<ScriptEntryInfoOwned>,
    /// Where the flag of a new one stands.
    pub(crate) at: SessionTime,
    pub(crate) act: Act,
    pub(crate) passes: EntryPasses,
    /// The track and the condition.
    pub(crate) settings: MaxLen<String, ENTRY_SETTINGS_MAX>,
}

/// A command on a tour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TourCall {
    /// Presses Next on the caption.
    Next,
    /// The person's hand moved the view.
    TakeOver,
}

/// A command on a span of the timeline.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum SpanCall {
    /// Puts a script, or a new one, over it.
    PutOver(TimeRange, Put),
    /// Runs its scripts on the bench, a step at most so late.
    Bench(TimeRange, Millis<u32>),
    /// Stops the bench run.
    StopBench,
    /// Runs its checks, or all of the project.
    Verify(Option<TimeRange>),
    /// Puts a check on this stretch of a track.
    PutCheck(TrackRef, TimeRange, CheckKind),
}

impl Call {
    /// What did not happen when it is refused.
    pub(crate) const fn refused(&self) -> &'static str {
        match self {
            Self::Put(..) => "The script was not put on the timeline",
            Self::Change(..) => "The script on the timeline did not change",
            Self::Remove(_) => "The script stays on the timeline",
            Self::Wait(_) => "Nothing waits for the item",
            Self::Agree(_) => "The scripts will not run",
            Self::Switch(_) => "The scripts were not switched",
            Self::Run(_) => "The script did not run",
            Self::StopAll => "The scripts did not stop",
            Self::Span(call) => call.refused(),
            Self::Tour(call) => call.refused(),
        }
    }
}

impl TourCall {
    /// What did not happen when it is refused.
    const fn refused(self) -> &'static str {
        match self {
            Self::Next => "The tour did not go on",
            Self::TakeOver => "The scripts may still move the view",
        }
    }
}

impl SpanCall {
    /// What did not happen when it is refused.
    const fn refused(&self) -> &'static str {
        match self {
            Self::PutOver(..) => "The script was not put on the timeline",
            Self::Bench(..) => "The bench run did not start",
            Self::StopBench => "The bench run did not stop",
            Self::Verify(_) => "The checks did not run",
            Self::PutCheck(..) => "The check was not put on the timeline",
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

// spirit-level: allow(function-complexity) one command per call, a split would scatter them
async fn made(api: Caller, call: Call) -> Result<Option<ScriptId>, Refused> {
    let (cx, scripts) = (api.cx(), api.scripts());
    let entries = scripts.entries();
    match call {
        Call::Put(what, at) => return put_at(&api, what, EntryPlace::Moment(at)).await,
        Call::Change(entry, base, change) => entries.change(&cx, entry, base, change).await.map(drop),
        Call::Remove(entry) => {
            let one = MaxLen::new(vec![entry]).expect("one entry is within the limit");
            entries.remove(&cx, one).await
        }
        Call::Wait(call) => return wait(&api, *call).await.map(|()| None),
        Call::Agree(list) => entries.agree(&cx, list).await,
        Call::Switch(on) => entries.switch(&cx, on).await,
        Call::Run(entry) => entries.run(&cx, entry, None).await.map(drop),
        Call::StopAll => entries.stop_all(&cx).await,
        Call::Span(call) => return made_on_span(&api, call).await,
        Call::Tour(call) => return made_on_tour(&api, call).await.map(|()| None),
    }?;
    Ok(None)
}

/// Makes `call` over `api`.
async fn made_on_tour(api: &Caller, call: TourCall) -> Result<(), Refused> {
    let cx = api.cx();
    let went = match call {
        TourCall::Next => api.view().next(&cx).await,
        TourCall::TakeOver => api.view().take_over(&cx).await,
    };
    went.map_err(|error| Refused::of(error.to_string()))
}

/// Makes `call` over `api`.
async fn made_on_span(api: &Caller, call: SpanCall) -> Result<Option<ScriptId>, Refused> {
    let (cx, scripts) = (api.cx(), api.scripts());
    let entries = scripts.entries();
    match call {
        SpanCall::PutOver(span, what) => return put_at(api, what, EntryPlace::Stretch(span)).await,
        SpanCall::Bench(span, late_max) => entries.bench(&cx, span, late_max).await,
        SpanCall::StopBench => entries.stop_all(&cx).await,
        SpanCall::Verify(span) => entries.verify(&cx, span).await,
        SpanCall::PutCheck(track, range, kind) => return put_check(api, (track, range), kind).await.map(|()| None),
    }?;
    Ok(None)
}

/// Puts `what` at `place`; answers the program it made for that.
async fn put_at(api: &Caller, what: Put, place: EntryPlace) -> Result<Option<ScriptId>, Refused> {
    let (script, new) = match what {
        Put::Script(script) => (script, None),
        Put::New => {
            let new = sw_script_ui::create(api.clone(), ScriptUse::Program).await.map_err(Refused::of)?;
            (new, Some(new))
        }
    };
    put(api, script, (place, WHEN_NEW), MaxLen::default()).await?;
    Ok(new)
}

/// Puts a check of `kind` on the stretch `range` of `track`.
async fn put_check(api: &Caller, (track, range): (TrackRef, TimeRange), kind: CheckKind) -> Result<(), Refused> {
    let script = shipped::script_of(api, kind).await.map_err(Refused::of)?;
    let when = EntryWhen { runs: EntryRuns::AsCheck, ..WHEN_NEW };
    put(api, script, (EntryPlace::OnTrack { track, range }, when), MaxLen::default()).await
}

/// Has a script wait for an item as `call` says. An entry that is there changes in what is not so yet, its condition first:
/// one that waits never lacks it.
async fn wait(api: &Caller, call: WaitCall) -> Result<(), Refused> {
    let WaitCall { entry, at, act, passes, settings } = call;
    let script = shipped::acting(api, act).await.map_err(Refused::of)?;
    let when = EntryWhen { runs: EntryRuns::OnItem, passes, ..WHEN_NEW };
    let Some(was) = entry else {
        return put(api, script, (EntryPlace::Moment(at), when), settings).await;
    };
    let mut changes = Vec::new();
    if was.settings != settings {
        changes.push(ScriptEntryChangeOwned::Settings(settings));
    }
    if was.when != when {
        changes.push(ScriptEntryChangeOwned::When(when));
    }
    if was.script != script {
        changes.push(ScriptEntryChangeOwned::Script(script));
    }
    let mut version = was.version;
    for change in changes {
        version = api.scripts().entries().change(&api.cx(), was.entry, version, change).await?;
    }
    Ok(())
}

async fn put(
    api: &Caller,
    script: ScriptId,
    (place, when): (EntryPlace, EntryWhen),
    settings: MaxLen<String, ENTRY_SETTINGS_MAX>,
) -> Result<(), Refused> {
    let new = NewEntryOwned { place, script, when, settings };
    api.scripts().entries().put(&api.cx(), new).await?;
    Ok(())
}
