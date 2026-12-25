//! `scripts`: the scripts of each session, their check and their runs (SCR-1).
//!
//! The language is given by [Commands::use_scripts]; without one every command is refused, saying so. A run gets a
//! connection of its own, on which its calls pass the gate as an actor of kind tool with the rights of its starter.
//!
//! Who may run what:
//!
//! - The person sees what a program does before its first run, and again when the list grew or an agent changed the
//!   text ([ScriptsArea::seen]).
//! - An agent runs a program with its own permissions. Whether it says that the list was seen changes nothing.
//! - An analysis and a decoder run by themselves when their input grows. One that came with a project waits until the
//!   person asks to run it here; no agent and no script ends that wait. Once the app met a script from elsewhere, what
//!   an agent writes waits too: it may be that script under another name.

mod drafts;
mod ending;
mod listing;
mod texts;

pub use drafts::ScriptDraft;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use ending::at_quit;
pub use ending::{ScriptsEnd, StaysOn};
pub(crate) use ending::{acted, closed, end_of, left_by};
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use texts::opened;
pub(crate) use texts::project_changed;

use crate::process::Process;
use crate::state::Session;
use crate::working::Program;
use crate::{Commands, Served};
use listing::{is_new, listed, trust, writer_of};
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use sw_actors::{Connection, ProjectKey, Trust};
use sw_api::ScopewrightByPath;
use sw_api_types::{ActorId, ActorInfoOwned, ActorKind, PATH_MAX, SessionId, SessionTime};
use sw_script::{
    Api, Checked, CleansUp, Follow, Language, Limits, Named, NewRun, RunOf, Runs, StartError, Started, Store, Table, Time, check, store,
};
use sw_script_api::{
    CheckReportOwned, NewScriptOwned, OutputPageOwned, RUNS_KEPT_MAX, SCRIPT_NAME_MAX, SCRIPTS_MAX, ScriptId, ScriptInfoOwned,
    ScriptRevision, ScriptRunEventOwned, ScriptRunId, ScriptRunOn, ScriptRunOwned, ScriptRunSpec, ScriptTextOwned, ScriptUse, ScriptsError,
    TextChangeOwned,
};
use sw_session_api::ChangeKind;
use sw_session_host::Clock;
use sw_session_host::calls::{connection, invalid};
use sw_session_host::host::blocking;
use sw_session_host::lock::locked;
use sw_settings::{ConfirmScript, ScriptsSettings};
use texts::{List, Place, Texts, Write};
use wire_weaver::CallContext;
use wire_weaver::call::{BoxFuture, CallError, Error, ItemStream};
use ww_api::prelude::MaxLen;
use ww_si::Index;
use ww_si::units::Line;

/// The first connection number of a script: above the views' that ask (`asking`), below the tabs' (`tabs`).
const SCRIPTS_FIRST: u32 = (1 << 14) + (1 << 13) + (1 << 12);
/// The numbers for scripts: more than run at once, since a run's connection leaves after its end is told.
const SCRIPTS_NUMBERS: u32 = 64;

/// What a run is called whose script has a blank name: one of a project from elsewhere.
const NAMELESS: &str = "script";

/// Why a script gets no blank name.
const BLANK_NAME: &str = "a script's name is not blank";

/// Why a session without a language refuses the commands.
pub(crate) const NO_LANGUAGE: &str = if cfg!(target_arch = "wasm32") {
    "scripts run only in the desktop app: a browser page has no processes for them"
} else {
    "this app runs no scripts: it has no language for them"
};

/// The name of the work that checks a text.
const CHECK_TASK: &str = "sw-script-check";

/// What these commands answer.
type Reply<T> = Result<T, CallError<ScriptsError>>;

/// What a check in `language` finds in `text` with the commands of `table`, which it gives back.
///
/// A long text takes seconds, so the check has a thread that may block: the one that serves calls goes on.
pub(crate) async fn checked(
    process: &Process,
    language: &Arc<dyn Language>,
    text: &ScriptTextOwned,
    table: Table,
) -> Result<(Table, Checked), Error> {
    let (language, used_as, text) = (Arc::clone(language), text.info.used_as, text.text.to_string());
    let work = move || {
        let mut checked = language.check(&text, used_as, &table);
        check::common(&text, used_as, &mut checked);
        (table, checked)
    };
    blocking(&*process.tasks, CHECK_TASK, work).await
}

/// The scripts of the process: the language, the texts of each session, and the runs.
#[derive(Default)]
pub(crate) struct Scripting {
    language: Mutex<Option<(Arc<dyn Language>, ScriptsSettings)>>,
    texts: Mutex<Texts>,
    pub(crate) runs: Runs,
    pub(crate) drafts: drafts::Drafts,
    /// What the scripts of projects that closed left on, until the app takes it.
    stays_on: Mutex<Vec<StaysOn>>,
}

impl Scripting {
    /// Runs scripts in `language` from now on.
    pub(crate) fn use_language(&self, language: Arc<dyn Language>, settings: ScriptsSettings) {
        *locked(&self.language) = Some((language, settings));
    }

    /// The language scripts are written in, once the app gave one.
    pub(crate) fn language(&self) -> Option<Arc<dyn Language>> {
        locked(&self.language).as_ref().map(|(language, _)| language.clone())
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

/// Tells the actors which calls of the script on this connection take back what its run did.
struct TakesBack(Arc<Process>, Connection);

impl CleansUp for TakesBack {
    fn cleans_up(&self, path: Option<&str>) {
        self.0.actors.cleans_up(self.1, path);
    }
}

/// The connection of a run; it leaves when this drops.
struct ScriptConnection(Commands);

impl Drop for ScriptConnection {
    fn drop(&mut self) {
        self.0.process.actors.leave(self.0.caller);
    }
}

/// Tells the session that a run started, and that it ended when this drops.
pub(crate) struct Told {
    process: Arc<Process>,
    session: SessionId,
}

impl Told {
    pub(crate) fn new(process: &Arc<Process>, session: SessionId) -> Self {
        Self { process: process.clone(), session }
    }

    fn note(&self) {
        if let Some(session) = self.process.with_sessions(|sessions| sessions.get(self.session).cloned()) {
            session.note(ChangeKind::Scripts);
        }
    }
}

impl Drop for Told {
    fn drop(&mut self) {
        self.note();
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

/// A script with what an agent did to it since the person last ran it.
struct Read {
    text: ScriptTextOwned,
    /// The agent behind each line.
    lines: Vec<Option<ActorId>>,
    /// What agents did to it, in words.
    by_agents: Vec<String>,
}

/// A script about to run, read and checked.
struct Ready {
    /// The caller's when the run was asked for. The caller may attach to another one while the script is checked.
    session: Arc<Session>,
    /// The project it held then.
    project: ProjectKey,
    text: ScriptTextOwned,
    table: Table,
    trust: Trust,
    language: Arc<dyn Language>,
    settings: ScriptsSettings,
    /// What the person saw of it; `None` for a run of an agent.
    seen: Option<Seen>,
}

/// What a person who starts a run saw of the script, noted once it started.
struct Seen {
    /// What it does.
    listed: BTreeSet<String>,
    /// They saw that list, now or before.
    is_seen: bool,
    /// They did not see it before.
    is_new: bool,
}

impl<'a> ScriptsArea<'a> {
    pub(crate) fn new(process: &'a Arc<Process>) -> Self {
        Self { process }
    }

    fn language(&self) -> Result<(Arc<dyn Language>, ScriptsSettings), Error> {
        locked(&self.process.scripts.language).clone().ok_or_else(|| Error::unavailable(NO_LANGUAGE))
    }

    /// The caller's session, its scripts as its project holds them now. Refused without a language.
    async fn here(&self, cx: &CallContext) -> Result<Arc<Session>, Error> {
        self.language()?;
        self.read(cx).await
    }

    /// The same without a language too: a project keeps its scripts in an app that runs none.
    async fn read(&self, cx: &CallContext) -> Result<Arc<Session>, Error> {
        texts::read_lists(self.process).await?;
        let session = self.process.session(cx)?;
        texts::follow(self.process, &session);
        Ok(session)
    }

    /// `script` of `session`.
    fn text(&self, session: &Session, script: ScriptId) -> Reply<Read> {
        let mut texts = locked(&self.process.scripts.texts);
        let (store, known) = texts.read(session.id);
        let text = store.get(script, known).map_err(CallError::Api)?;
        let lines = store.lines(script).map_err(CallError::Api)?.to_vec();
        let by_agents = store.by_agents(script).map_err(CallError::Api)?;
        Ok(Read { text, lines, by_agents })
    }

    /// Writes the text `plan` gives, and keeps it on this PC when it is known from now on. Returns its number and its
    /// revision.
    async fn write_text(
        &self,
        cx: &CallContext,
        plan: impl Fn(&Store) -> Result<sw_script::store::Put, ScriptsError>,
    ) -> Reply<(ScriptId, ScriptRevision)> {
        let session = self.here(cx).await?;
        let (write, is_learned) = texts::change(self.process, cx, &session, |store| plan(store).map(Write::Text))?;
        let (Write::Text(put) | Write::Name(put)) = write else {
            return Err(Error::internal("a text was planned and something else written").into());
        };
        let made = (ScriptId(put.script.id), ScriptRevision(put.script.revision));
        if is_learned {
            texts::remember(self.process, List::Known, &[put.script.text.into_inner()]).await;
        }
        Ok(made)
    }

    fn session(&self, cx: &CallContext) -> Result<SessionId, Error> {
        self.process.session(cx).map(|session| session.id)
    }

    fn caller(&self, cx: &CallContext) -> Result<ActorInfoOwned, Error> {
        self.process.actors.me(connection(cx)).map_err(|error| Error::denied(error.to_string()))
    }

    fn actor(&self, cx: &CallContext) -> Result<ActorId, Error> {
        self.caller(cx).map(|caller| caller.id)
    }

    /// `run`, when it is one of the caller's session that the caller sees.
    fn run_of(&self, cx: &CallContext, run: ScriptRunId) -> Reply<ScriptRunId> {
        let session = self.session(cx)?;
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
        let commands = Commands {
            process: self.process.clone(),
            caller: connection(cx),
            project: None,
        };
        let table = commands.script_api().table().await?;
        let checked = checked(self.process, language, text, table).await?;
        // the project may have closed while its script was checked
        self.process.session(cx)?;
        Ok(checked)
    }

    /// The program `spec` names, checked, with what its starter lets it do.
    async fn ready(&self, cx: &CallContext, spec: &ScriptRunSpec) -> Reply<Ready> {
        let (language, settings) = self.language()?;
        let session = self.here(cx).await?;
        let project = session.key();
        let Read { text, .. } = self.text(&session, spec.script)?;
        if text.info.revision != spec.revision {
            return Err(CallError::Api(ScriptsError::Changed { now: text.info.revision }));
        }
        let (table, checked) = self.checked(cx, &language, &text).await?;
        if let Some(error) = check::first_error(&checked) {
            return Err(CallError::Api(ScriptsError::Faulty { at: error.at }));
        }
        if text.info.used_as != ScriptUse::Program {
            self.allow(cx, &session, text).await?;
            return Err(CallError::Api(ScriptsError::NotAProgram));
        }
        let seen = self.seen(cx, (&session, &text), (spec, settings.confirm), listed(&checked.calls))?;
        let trust = trust(settings.confirm, &checked.calls);
        Ok(Ready { session, project, text, table, trust, language, settings, seen })
    }

    /// Whether the person who starts the script `text` saw what it does, `listed`; refuses while they did not. A list
    /// that changed since they saw it is another one. `None` for an agent: it is asked at each call instead, and what
    /// it says about the list counts for nothing.
    fn seen(
        &self,
        cx: &CallContext,
        (session, text): (&Session, &ScriptTextOwned),
        (spec, confirm): (&ScriptRunSpec, ConfirmScript),
        listed: BTreeSet<String>,
    ) -> Reply<Option<Seen>> {
        if self.caller(cx)?.kind != ActorKind::Person {
            return Ok(None);
        }
        let was_seen = locked(&self.process.scripts.texts).saw(session.id, text, &listed);
        let was_seen = was_seen.map_err(CallError::Api)?;
        let is_seen = spec.seen == Some(texts::list_id(&text.text, &listed)) || was_seen;
        if confirm == ConfirmScript::WhenNew && !is_seen {
            return Err(CallError::Api(ScriptsError::Unseen));
        }
        Ok(Some(Seen { listed, is_seen, is_new: is_seen && !was_seen }))
    }

    /// Notes that the person's run of `text` started, whose list they saw as `seen` says: its text is known on this PC,
    /// and what agents wrote in it is no news any more.
    async fn note_started(&self, session: &Session, text: &ScriptTextOwned, Seen { listed, is_seen, is_new }: Seen) {
        let is_known = {
            let mut texts = locked(&self.process.scripts.texts);
            texts.runs(session.id, text, is_seen.then_some(&listed));
            texts.knows(&text.text)
        };
        if !is_known {
            texts::remember(self.process, List::Known, &[text.text.to_string()]).await;
        }
        if is_new {
            texts::remember(self.process, List::Seen, &[texts::with_list(&text.text, &listed)]).await;
        }
        let ran = locked(&self.process.scripts.texts).ran(&Place::of(session), text.info.script, &listed);
        texts::remember(self.process, List::Ran, &ran).await;
    }

    /// Lets the analysis or decoder `text`, which came with a project, run by itself from now on, when the person asks
    /// to run it. Nobody else ends its wait.
    async fn allow(&self, cx: &CallContext, session: &Arc<Session>, text: ScriptTextOwned) -> Result<(), Error> {
        let caller = self.caller(cx)?;
        if caller.kind != ActorKind::Person || !text.info.waits {
            return Ok(());
        }
        texts::remember(self.process, List::Known, &[text.text.into_inner()]).await;
        texts::tell(self.process, session, caller.id, [text.info.script]);
        Ok(())
    }

    /// Joins the script `name` as an actor of its own that works in `project`, for the caller of `cx`.
    fn join(&self, cx: &CallContext, project: ProjectKey, (name, trust): (&str, Trust)) -> Result<(ScriptConnection, ActorId), Error> {
        let of = connection(cx);
        let taken = self.process.actors.connections();
        let free = (SCRIPTS_FIRST..SCRIPTS_FIRST + SCRIPTS_NUMBERS).map(Connection).find(|free| !taken.contains(free));
        let connection = free.ok_or_else(|| Error::unavailable("no connection is free for another script"))?;
        // Before the script joins, while its starter surely sits there: it never acts without its starter's bounds.
        let seat = locked(&self.process.seats).seat_of(of);
        let now = self.process.clock.now();
        let joined = self.process.actors.join_script(connection, of, (name, trust), now);
        let actor = joined.map_err(|error| Error::denied(error.to_string()))?;
        let commands = Commands { process: self.process.clone(), caller: connection, project: None };
        let held = ScriptConnection(commands);
        locked(&self.process.seats).take_as(connection, seat);
        let project = self.process.open_project(project.session).filter(|(open, _)| *open == project);
        let (project, _) = project.ok_or_else(|| Error::unavailable("the script's project closed before the run started"))?;
        locked(&self.process.works).join_script((connection, Program::Actor(actor)), of, project);
        Ok((held, actor))
    }
}

impl sw_script_api::Scripts for ScriptsArea<'_> {
    async fn list(&self, cx: &CallContext) -> Reply<MaxLen<Vec<ScriptInfoOwned>, SCRIPTS_MAX>> {
        let session = self.read(cx).await?;
        let mut texts = locked(&self.process.scripts.texts);
        let (store, known) = texts.read(session.id);
        Ok(store.list(known))
    }

    async fn get(&self, cx: &CallContext, script: ScriptId) -> Reply<ScriptTextOwned> {
        let session = self.here(cx).await?;
        self.text(&session, script).map(|read| read.text)
    }

    async fn create(&self, cx: &CallContext, script: NewScriptOwned) -> Reply<ScriptId> {
        let purpose = store::purpose(script.used_as).ok_or_else(|| invalid(0, "this version does not know this use of a script"))?;
        if script.name.trim().is_empty() {
            return Err(invalid(0, BLANK_NAME));
        }
        let plan = |store: &Store| store.created(script.name.clone(), purpose, script.text.clone());
        self.write_text(cx, plan).await.map(|(script, _)| script)
    }

    async fn edit(&self, cx: &CallContext, script: ScriptId, base: ScriptRevision, change: TextChangeOwned) -> Reply<ScriptRevision> {
        let plan = |store: &Store| store.edited(script, base, &change);
        self.write_text(cx, plan).await.map(|(_, revision)| revision)
    }

    async fn rename(&self, cx: &CallContext, script: ScriptId, name: MaxLen<String, SCRIPT_NAME_MAX>) -> Reply<()> {
        if name.trim().is_empty() {
            return Err(invalid(1, BLANK_NAME));
        }
        let session = self.here(cx).await?;
        texts::change(self.process, cx, &session, |store| store.renamed(script, name.clone()).map(Write::Name)).map(drop)
    }

    async fn remove(&self, cx: &CallContext, script: ScriptId) -> Reply<()> {
        let session = self.here(cx).await?;
        let runs = self.process.scripts.runs.list(session.id);
        if runs.iter().any(|run| run.script == script && run.ended.is_none()) {
            return Err(CallError::Api(ScriptsError::Runs));
        }
        texts::change(self.process, cx, &session, |store| store.item(script).map(Write::Remove)).map(drop)
    }

    async fn check(&self, cx: &CallContext, script: ScriptId) -> Reply<CheckReportOwned> {
        let (language, _) = self.language()?;
        let session = self.here(cx).await?;
        let Read { text, lines, by_agents } = self.text(&session, script)?;
        let (_, mut checked) = self.checked(cx, &language, &text).await?;
        check::by_agents(&mut checked, by_agents);
        let (listed, place) = (listed(&checked.calls), Place::of(&session));
        let (is_seen, new) = {
            let mut texts = locked(&self.process.scripts.texts);
            let is_seen = texts.saw(session.id, &text, &listed).map_err(CallError::Api)?;
            (is_seen, texts.new_since(&place, script, &listed))
        };
        let list = texts::list_id(&text.text, &listed);
        let marks = |call: &Named| check::Marks {
            changed_by: writer_of(&lines, call.at),
            is_new: is_new(&new, call),
        };
        Ok(check::report(&checked, text.info.revision, (list, is_seen), &marks))
    }

    async fn run(&self, cx: &CallContext, spec: ScriptRunSpec) -> Reply<ScriptRunId> {
        match spec.on {
            ScriptRunOn::Session => {}
            ScriptRunOn::Demo => return crate::script_demo::run(self.process, cx, spec).await,
            ScriptRunOn::Unknown(_) => return Err(invalid(0, "this version does not know what to run it on")),
        }
        let started_by = self.actor(cx)?;
        let ready = self.ready(cx, &spec).await?;
        let session = ready.session;
        let (held, actor) = self.join(cx, ready.project, (actor_name(&ready.text.info.name), ready.trust))?;
        let new = NewRun {
            of: RunOf {
                session: session.id,
                script: spec.script,
                revision: spec.revision,
                used_as: ready.text.info.used_as,
                actor,
                started_by,
                on: ScriptRunOn::Session,
            },
            text: ready.text.text.to_string(),
            language: ready.language,
            api: held.0.script_api(),
            table: Arc::new(ready.table),
            time: Arc::new(ScriptTime(self.process.clock.clone())),
            limits: Limits::default(),
            at_end: ending::at_end(ready.settings.at_end),
            cleans_up: Some(Arc::new(TakesBack(self.process.clone(), held.0.caller))),
            output_folder: self.process.script_output(),
            // dropped in this order: the end is told once the run's connection left
            keep: Box::new((held, Told::new(self.process, session.id))),
        };
        match self.process.scripts.runs.start(new) {
            Ok(Started(run)) => {
                session.note(ChangeKind::Scripts);
                // its agent may have been stopped or have left before the run was in the list
                self.process.end_scripts();
                if let Some(seen) = ready.seen {
                    self.note_started(&session, &ready.text, seen).await;
                }
                Ok(run)
            }
            Err(StartError::Full) => Err(CallError::Api(ScriptsError::Runs)),
            Err(error @ (StartError::Closing | StartError::Thread(_))) => Err(Error::unavailable(error.to_string()).into()),
        }
    }

    async fn runs(&self, cx: &CallContext) -> Reply<MaxLen<Vec<ScriptRunOwned>, RUNS_KEPT_MAX>> {
        let seen = self.process.actors.seen_by(connection(cx));
        let mut runs = self.process.scripts.runs.list(self.session(cx)?).into_inner();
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

    async fn leave_on(&self, cx: &CallContext, path: MaxLen<String, PATH_MAX>) -> Reply<()> {
        if self.caller(cx)?.kind != ActorKind::Person {
            return Err(Error::denied("only the person says that something may stay on").into());
        }
        let session = self.process.session(cx)?;
        if self.process.scripts.runs.leave_on(session.id, &path) {
            session.note(ChangeKind::Scripts);
        }
        Ok(())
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

/// The name the run of a script called `name` acts under.
pub(crate) fn actor_name(name: &str) -> &str {
    if name.trim().is_empty() { NAMELESS } else { name }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_script_without_a_name_acts_under_one() {
        assert_eq!([actor_name(""), actor_name(" \t"), actor_name("power")], [NAMELESS, NAMELESS, "power"]);
    }
}
