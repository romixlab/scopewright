//! What the person does with the scripts of a timeline, as commands of the session.

use std::fmt;
use sw_api::Caller;
use sw_api_types::{EntryRef, SessionTime};
use sw_script_api::{
    CallListId, EntriesError, EntryPasses, EntryPlace, EntryRuns, EntryWays, EntryWhen, NewEntryOwned, ScriptEntryChangeOwned, ScriptId,
    ScriptUse, ScriptsError,
};
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;

/// When the script of a new entry runs: each time play meets it, forwards.
const WHEN_NEW: EntryWhen = EntryWhen {
    runs: EntryRuns::InPlay,
    ways: EntryWays::Forwards,
    passes: EntryPasses::Each,
};

/// A command on the scripts of the timeline.
#[derive(Clone, Debug, PartialEq)]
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
}

impl Call {
    /// What did not happen when it is refused.
    pub(crate) const fn refused(&self) -> &'static str {
        match self {
            Self::Put(..) | Self::PutNew(_) => "The script was not put on the timeline",
            Self::Change(..) => "The script on the timeline did not change",
            Self::Remove(_) => "The script stays on the timeline",
            Self::Agree(_) => "The scripts will not run",
            Self::Switch(_) => "The scripts were not switched",
            Self::Run(_) => "The script did not run",
            Self::StopAll => "The scripts did not stop",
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
        Call::Put(script, at) => return put(&api, script, at).await.map(|()| None),
        Call::PutNew(at) => return put_new(&api, at).await.map(Some),
        Call::Change(entry, base, change) => entries.change(&cx, entry, base, change).await.map(drop),
        Call::Remove(entry) => {
            let one = MaxLen::new(vec![entry]).expect("one entry is within the limit");
            entries.remove(&cx, one).await
        }
        Call::Agree(list) => entries.agree(&cx, list).await,
        Call::Switch(on) => entries.switch(&cx, on).await,
        Call::Run(entry) => entries.run(&cx, entry, None).await.map(drop),
        Call::StopAll => entries.stop_all(&cx).await,
    }?;
    Ok(None)
}

/// Makes a program and puts it at the time `at`.
async fn put_new(api: &Caller, at: SessionTime) -> Result<ScriptId, Refused> {
    let refused = |text| Refused { text, is_unseen: false };
    let script = sw_script_ui::create(api.clone(), ScriptUse::Program).await.map_err(refused)?;
    put(api, script, at).await?;
    Ok(script)
}

async fn put(api: &Caller, script: ScriptId, at: SessionTime) -> Result<(), Refused> {
    let new = NewEntryOwned {
        place: EntryPlace::Moment(at),
        script,
        when: WHEN_NEW,
        settings: MaxLen::default(),
    };
    api.scripts().entries().put(&api.cx(), new).await?;
    Ok(())
}
