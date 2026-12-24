//! `scripts`: the scripts of each session, their check and their runs (SCR-1).
//!
//! The language is given by [Commands::use_scripts]; without one every command is refused, saying so. A run gets a
//! connection of its own, on which its calls pass the gate as an actor of kind tool with the rights of its starter.

use crate::calls::connection;
use crate::lock::locked;
use crate::process::Process;
use crate::{Clock, Commands, Served};
use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex};
use sw_actors::{Connection, Trust};
use sw_api::ScopewrightByPath;
use sw_api_types::{ActorId, ActorInfoOwned, ActorKind, SessionId, SessionTime};
use sw_script::{
    Api, AtEnd, Checked, Follow, Language, Limits, NewRun, RunOf, Runs, StartError, Started, Store, Table, Time, check, effects,
};
use sw_script_api::{
    CheckReportOwned, NewScriptOwned, OutputPageOwned, RUNS_KEPT_MAX, SCRIPT_NAME_MAX, SCRIPTS_MAX, ScriptId, ScriptInfoOwned,
    ScriptRevision, ScriptRunEventOwned, ScriptRunId, ScriptRunOn, ScriptRunOwned, ScriptRunSpec, ScriptTextOwned, ScriptUse, ScriptsError,
    TextChangeOwned,
};
use sw_settings::{ConfirmScript, ScriptEnd, ScriptsSettings};
use wire_weaver::CallContext;
use wire_weaver::call::{BoxFuture, CallError, Error, ItemStream};
use ww_api::prelude::MaxLen;
use ww_si::Index;
use ww_si::units::Line;

/// The first connection number of a script: above the views' that ask (`asking`), below the tabs' (`tabs`).
const SCRIPTS_FIRST: u32 = (1 << 14) + (1 << 13) + (1 << 12);
/// The numbers for scripts: more than run at once, since a run's connection leaves after its end is told.
const SCRIPTS_NUMBERS: u32 = 64;

/// Why a session without a language refuses the commands.
const NO_LANGUAGE: &str = if cfg!(target_arch = "wasm32") {
    "scripts run only in the desktop app: a browser page has no threads for them"
} else {
    "this app runs no scripts: it has no language for them"
};

/// What these commands answer.
type Reply<T> = Result<T, CallError<ScriptsError>>;

/// The scripts of the process: the language, the texts of each session, and the runs.
#[derive(Default)]
pub(crate) struct Scripting {
    language: Mutex<Option<(Arc<dyn Language>, ScriptsSettings)>>,
    stores: Mutex<HashMap<SessionId, Store>>,
    runs: Runs,
}

impl Scripting {
    /// Runs scripts in `language` from now on.
    pub(crate) fn use_language(&self, language: Arc<dyn Language>, settings: ScriptsSettings) {
        *locked(&self.language) = Some((language, settings));
    }

    /// Whether session `id` has a script, which keeps it open.
    pub(crate) fn holds(&self, id: SessionId) -> bool {
        locked(&self.stores).get(&id).is_some_and(|store| !store.is_empty())
    }

    /// Stops the runs of the scripts `actors`.
    pub(crate) fn end(&self, actors: &[ActorId]) {
        self.runs.stop_those_of(actors);
    }

    /// Stops the runs of session `id`, which closed, and forgets its scripts.
    pub(crate) fn forget(&self, id: SessionId) {
        self.runs.stop_all(id);
        locked(&self.stores).remove(&id);
    }
}

/// The session's clock as a run waits on it.
struct ScriptTime(Arc<dyn Clock>);

impl Time for ScriptTime {
    fn now(&self) -> SessionTime {
        self.0.now()
    }

    fn sleep_until(&self, at: SessionTime) -> BoxFuture<'static, ()> {
        self.0.sleep_until(at)
    }
}

/// The connection of a run; it leaves when this drops.
struct ScriptConnection(Commands);

impl Drop for ScriptConnection {
    fn drop(&mut self) {
        self.0.process.actors.leave(self.0.caller);
    }
}

impl Commands {
    /// The commands by path, as this handle's caller.
    fn script_api(&self) -> Api {
        let root = ScopewrightByPath::<Served>::new(self.clone().served()).with_api(crate::api());
        Api::new(Arc::new(root), self.caller())
    }
}

/// The `scripts` area, as [Commands] serves it.
pub struct ScriptsArea<'a> {
    process: &'a Arc<Process>,
}

/// A script about to run, read and checked.
struct Ready {
    text: ScriptTextOwned,
    table: Table,
    trust: Trust,
    language: Arc<dyn Language>,
    settings: ScriptsSettings,
}

impl<'a> ScriptsArea<'a> {
    pub(crate) fn new(process: &'a Arc<Process>) -> Self {
        Self { process }
    }

    fn language(&self) -> Result<(Arc<dyn Language>, ScriptsSettings), Error> {
        locked(&self.process.scripts.language).clone().ok_or_else(|| Error::unavailable(NO_LANGUAGE))
    }

    /// Runs `with` on the scripts of the caller's session.
    fn store<T>(&self, cx: &CallContext, with: impl FnOnce(&mut Store) -> Result<T, ScriptsError>) -> Reply<T> {
        self.language()?;
        let session = self.session(cx);
        with(locked(&self.process.scripts.stores).entry(session).or_default()).map_err(CallError::Api)
    }

    fn session(&self, cx: &CallContext) -> SessionId {
        let connection = connection(cx);
        self.process.with_sessions(|sessions| sessions.id_of(connection))
    }

    fn caller(&self, cx: &CallContext) -> Result<ActorInfoOwned, Error> {
        self.process.actors.me(connection(cx)).map_err(|error| Error::denied(error.to_string()))
    }

    fn actor(&self, cx: &CallContext) -> Result<ActorId, Error> {
        self.caller(cx).map(|caller| caller.id)
    }

    /// `run`, when it is one of the caller's session that the caller sees.
    fn run_of(&self, cx: &CallContext, run: ScriptRunId) -> Reply<ScriptRunId> {
        let session = self.session(cx);
        let seen = self.process.actors.seen_by(connection(cx));
        let is_here = self.process.scripts.runs.of(run).is_some_and(|of| of.session == session && seen.has(of.started_by));
        if is_here {
            Ok(run)
        } else {
            Err(CallError::Api(ScriptsError::UnknownRun))
        }
    }

    /// The commands there are for the caller, and what a check finds in `text` with them.
    async fn checked(&self, cx: &CallContext, language: &Arc<dyn Language>, text: &ScriptTextOwned) -> Result<(Table, Checked), Error> {
        let commands = Commands { process: self.process.clone(), caller: connection(cx) };
        let table = commands.script_api().table().await?;
        let mut checked = language.check(&text.text, text.info.used_as, &table);
        check::common(&text.text, text.info.used_as, &mut checked);
        Ok((table, checked))
    }

    /// The script `spec` names, checked, with what its starter lets it do.
    async fn ready(&self, cx: &CallContext, spec: &ScriptRunSpec) -> Reply<Ready> {
        let (language, settings) = self.language()?;
        let text = self.store(cx, |store| program(store, spec))?;
        let (table, checked) = self.checked(cx, &language, &text).await?;
        if let Some(error) = check::first_error(&checked) {
            return Err(CallError::Api(ScriptsError::Faulty { at: error.at }));
        }
        let risky = effects::risky(&checked.calls);
        self.seen(cx, spec, &settings, &risky)?;
        let trust = trust(settings.confirm, risky);
        Ok(Ready { text, table, trust, language, settings })
    }

    /// Notes that the person who starts `spec` saw its `risky` calls, or refuses while they did not. An agent is asked at
    /// each call instead.
    fn seen(&self, cx: &CallContext, spec: &ScriptRunSpec, settings: &ScriptsSettings, risky: &BTreeSet<String>) -> Reply<()> {
        if self.caller(cx)?.kind != ActorKind::Person {
            return Ok(());
        }
        let is_seen = settings.confirm != ConfirmScript::WhenNew || spec.seen;
        self.store(cx, |store| {
            if !is_seen && !store.saw(spec.script, risky)? {
                return Err(ScriptsError::Unseen);
            }
            store.sees(spec.script, risky.clone());
            Ok(())
        })
    }

    /// Joins the script `name` as an actor of its own, for the caller of `cx`.
    fn join(&self, cx: &CallContext, name: &str, trust: Trust) -> Result<(ScriptConnection, ActorId), Error> {
        let of = connection(cx);
        let taken = self.process.actors.connections();
        let free = (SCRIPTS_FIRST..SCRIPTS_FIRST + SCRIPTS_NUMBERS).map(Connection).find(|free| !taken.contains(free));
        let connection = free.ok_or_else(|| Error::unavailable("no connection is free for another script"))?;
        // Before the script joins, while its starter surely sits there: it never acts without its starter's bounds.
        let seat = locked(&self.process.seats).seat_of(of);
        let now = self.process.clock.now();
        let joined = self.process.actors.join_script(connection, of, (name, trust), now);
        let actor = joined.map_err(|error| Error::denied(error.to_string()))?;
        let commands = Commands { process: self.process.clone(), caller: connection };
        let held = ScriptConnection(commands);
        locked(&self.process.seats).take_as(connection, seat);
        self.process.forget_maker(connection);
        // The seat names the project also when the starter just left; one of no tile is on the project it looks at.
        let seated = self.process.seated_in(connection);
        self.process.with_sessions(|sessions| {
            let session = seated.unwrap_or_else(|| sessions.id_of(of));
            sessions.bind(connection, session, false)
        });
        Ok((held, actor))
    }
}

impl sw_script_api::Scripts for ScriptsArea<'_> {
    async fn list(&self, cx: &CallContext) -> Reply<MaxLen<Vec<ScriptInfoOwned>, SCRIPTS_MAX>> {
        self.store(cx, |store| Ok(store.list()))
    }

    async fn get(&self, cx: &CallContext, script: ScriptId) -> Reply<ScriptTextOwned> {
        self.store(cx, |store| store.get(script))
    }

    async fn create(&self, cx: &CallContext, script: NewScriptOwned) -> Reply<ScriptId> {
        let actor = self.actor(cx)?;
        self.store(cx, |store| store.create(script, actor))
    }

    async fn edit(&self, cx: &CallContext, script: ScriptId, base: ScriptRevision, change: TextChangeOwned) -> Reply<ScriptRevision> {
        let actor = self.actor(cx)?;
        self.store(cx, |store| store.edit(script, base, &change, actor))
    }

    async fn rename(&self, cx: &CallContext, script: ScriptId, name: MaxLen<String, SCRIPT_NAME_MAX>) -> Reply<()> {
        self.store(cx, |store| store.rename(script, name))
    }

    async fn remove(&self, cx: &CallContext, script: ScriptId) -> Reply<()> {
        self.store(cx, |store| store.remove(script))
    }

    async fn check(&self, cx: &CallContext, script: ScriptId) -> Reply<CheckReportOwned> {
        let (language, _) = self.language()?;
        let text = self.store(cx, |store| store.get(script))?;
        let (_, checked) = self.checked(cx, &language, &text).await?;
        let is_seen = self.store(cx, |store| store.saw(script, &effects::risky(&checked.calls)))?;
        Ok(check::report(&checked, text.info.revision, is_seen))
    }

    async fn run(&self, cx: &CallContext, spec: ScriptRunSpec) -> Reply<ScriptRunId> {
        if spec.on != ScriptRunOn::Session {
            // TODO(SCR-1): a run on the demo
            return Err(Error::unimplemented("a script on the demo").into());
        }
        let started_by = self.actor(cx)?;
        let ready = self.ready(cx, &spec).await?;
        let (held, actor) = self.join(cx, &ready.text.info.name, ready.trust)?;
        let new = NewRun {
            of: RunOf {
                session: self.process.with_sessions(|sessions| sessions.id_of(held.0.caller)),
                script: spec.script,
                revision: spec.revision,
                used_as: ready.text.info.used_as,
                actor,
                started_by,
            },
            text: ready.text.text.to_string(),
            language: ready.language,
            api: held.0.script_api(),
            table: Arc::new(ready.table),
            time: Arc::new(ScriptTime(self.process.clock.clone())),
            limits: Limits::default(),
            at_end: match ready.settings.at_end {
                ScriptEnd::ListLeftOn => AtEnd::ListLeftOn,
                ScriptEnd::PutBack => AtEnd::PutBack,
                ScriptEnd::Nothing => AtEnd::Nothing,
            },
            keep: Box::new(held),
        };
        match self.process.scripts.runs.start(new) {
            Ok(Started(run)) => {
                // Its agent may have left before the run was in the list.
                self.process.end_left_scripts();
                Ok(run)
            }
            Err(StartError::Full) => Err(CallError::Api(ScriptsError::Runs)),
            Err(error @ StartError::Thread(_)) => Err(Error::unavailable(error.to_string()).into()),
        }
    }

    async fn runs(&self, cx: &CallContext) -> Reply<MaxLen<Vec<ScriptRunOwned>, RUNS_KEPT_MAX>> {
        let seen = self.process.actors.seen_by(connection(cx));
        let mut runs = self.process.scripts.runs.list(self.session(cx)).into_inner();
        runs.retain(|run| seen.has(run.started_by));
        Ok(MaxLen::new(runs).expect("no more than were listed"))
    }

    async fn status(&self, cx: &CallContext, run: ScriptRunId) -> Reply<ScriptRunOwned> {
        let run = self.run_of(cx, run)?;
        self.process.scripts.runs.status(run).ok_or(CallError::Api(ScriptsError::UnknownRun))
    }

    async fn stop(&self, cx: &CallContext, run: ScriptRunId) -> Reply<()> {
        let run = self.run_of(cx, run)?;
        known(self.process.scripts.runs.stop(run))
    }

    async fn pause(&self, cx: &CallContext, run: ScriptRunId, paused: bool) -> Reply<()> {
        let run = self.run_of(cx, run)?;
        known(self.process.scripts.runs.pause(run, paused))
    }

    async fn output(&self, cx: &CallContext, run: ScriptRunId, from: Index<Line, u32>, limit: u16) -> Reply<OutputPageOwned> {
        let run = self.run_of(cx, run)?;
        self.process.scripts.runs.output(run, from, limit).ok_or(CallError::Api(ScriptsError::UnknownRun))
    }

    async fn follow(
        &self,
        cx: &CallContext,
        run: ScriptRunId,
    ) -> Result<Result<((), ItemStream<ScriptRunEventOwned>), ScriptsError>, Error> {
        let followed = self.run_of(cx, run).ok().and_then(|run| self.process.scripts.runs.follow(run));
        Ok(followed.map(|follow| ((), events(follow))).ok_or(ScriptsError::UnknownRun))
    }
}

/// The events of `follow` as a stream.
fn events(follow: Follow) -> ItemStream<ScriptRunEventOwned> {
    Box::pin(futures_lite::stream::unfold(follow, |mut follow| async move {
        let event = follow.next().await?;
        Some((Ok(event), follow))
    }))
}

fn known(is_known: bool) -> Reply<()> {
    if is_known {
        Ok(())
    } else {
        Err(CallError::Api(ScriptsError::UnknownRun))
    }
}

/// The text of the program `spec` asks for, at the revision it names.
fn program(store: &Store, spec: &ScriptRunSpec) -> Result<ScriptTextOwned, ScriptsError> {
    let text = store.get(spec.script)?;
    if text.info.used_as != ScriptUse::Program {
        return Err(ScriptsError::NotAProgram);
    }
    if text.info.revision != spec.revision {
        return Err(ScriptsError::Changed { now: text.info.revision });
    }
    Ok(text)
}

/// Which of its `risky` calls a script makes without a question.
fn trust(confirm: ConfirmScript, risky: BTreeSet<String>) -> Trust {
    match confirm {
        ConfirmScript::WhenNew => Trust::Listed(risky.into_iter().collect()),
        ConfirmScript::EachRisky => Trust::Asks,
        ConfirmScript::Never => Trust::Every,
    }
}
