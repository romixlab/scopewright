//! `scripts`: the scripts of each session, their check and their runs (SCR-1).
//!
//! The language is given by [Scripting::use_language]; without one every command is refused, saying so. A run gets a
//! connection of its own, on which its calls pass the gate as an actor of kind tool with the rights of its starter.
//!
//! Who may run what:
//!
//! - The person sees what a program does before its first run, and again when the list grew or an agent changed the
//!   text ([ScriptsArea::seen]).
//! - An agent runs a program with its own permissions. Whether it says that the list was seen changes nothing.
//! - An analysis and a decoder run by themselves when their input grows, a look when its track is on the screen. One that came with a project waits until the
//!   person asks to run it here; no agent and no script ends that wait. Once the app met a script from elsewhere, what
//!   an agent writes waits too: it may be that script under another name.

mod drafts;
mod ending;
mod host;
mod listing;
mod marks;
mod names;
mod running;
mod safe;
mod taken;
mod texts;

pub use drafts::keep_draft;
#[cfg(not(target_arch = "wasm32"))]
pub use ending::at_quit;
pub use ending::{ScriptsEnd, StaysOn, acted, closed, end_all, end_of, left_by, left_on, running, take_left_on};
pub use host::{ScriptHost, ScriptedSession};
pub use running::Told;
pub use sw_script::ScriptDraft;
pub use taken::Taken;
#[cfg(not(target_arch = "wasm32"))]
pub use texts::opened;
pub use texts::project_changed;

use listing::{is_new, listed, trust, writer_of};
use running::{ScriptConnection, ScriptTime, TakesBack};
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use sw_actors::{Connection, ProjectKey, Trust};
use sw_api_types::eventfull_core::PathEditOwned;
use sw_api_types::{ActorId, ActorInfoOwned, ActorKind, PATH_MAX, SessionId};
use sw_script::{Checked, Follow, Language, Limits, Named, NewRun, RunOf, Runs, Safe, StartError, Started, Store, Table, check, store};
use sw_script_api::{
    CheckReportOwned, NewScriptOwned, OutputPageOwned, RUNS_KEPT_MAX, SCRIPT_NAME_MAX, SCRIPTS_MAX, ScriptId, ScriptInfoOwned,
    ScriptRevision, ScriptRunEventOwned, ScriptRunId, ScriptRunOn, ScriptRunOwned, ScriptRunSpec, ScriptTextOwned, ScriptUse, ScriptsError,
    TextChangeOwned,
};
use sw_session_api::ChangeKind;
use sw_session_host::calls::{connection, invalid};
use sw_session_host::host::blocking;
use sw_session_host::lock::locked;
use sw_settings::{ConfirmScript, ScriptsSettings};
use texts::{List, Place, Texts, Write};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error, ItemStream};
use ww_api::prelude::MaxLen;
use ww_si::units::{Byte, Item, Line};
use ww_si::{Count, Index};

/// The first connection number of a script: above the views' that ask (`asking`), below the tabs' (`tabs`).
const SCRIPTS_FIRST: u32 = (1 << 14) + (1 << 13) + (1 << 12);
/// The numbers for scripts: more than run at once, since a run's connection leaves after its end is told.
const SCRIPTS_NUMBERS: u32 = 64;

/// What a run is called whose script has a blank name: one of a project from elsewhere.
const NAMELESS: &str = "script";

/// Most bytes of the texts of an older version that one entry brings in: a project takes entries of 3 MiB. It is far more than
/// one script has.
const BROUGHT_IN_MAX: usize = 2 << 20;

/// Why a session without a language refuses the commands.
pub const NO_LANGUAGE: &str = if cfg!(target_arch = "wasm32") {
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
pub async fn checked<H: ScriptHost>(
    host: &H,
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
    blocking(&**host.tasks(), CHECK_TASK, work).await
}

/// The scripts of the process: the language, the texts of each session, and the runs.
#[derive(Default)]
pub struct Scripting {
    language: Mutex<Option<(Arc<dyn Language>, ScriptsSettings)>>,
    texts: Mutex<Texts>,
    /// The runs, those that ended too.
    pub runs: Runs,
    /// What the person typed and did not save yet.
    pub drafts: sw_script::Drafts,
    /// What the scripts of projects that closed left on, until the app takes it.
    stays_on: Mutex<Vec<StaysOn>>,
}

impl Scripting {
    /// Runs scripts in `language` from now on.
    pub fn use_language(&self, language: Arc<dyn Language>, settings: ScriptsSettings) {
        *locked(&self.language) = Some((language, settings));
    }

    /// The language scripts are written in, once the app gave one.
    pub fn language(&self) -> Option<Arc<dyn Language>> {
        locked(&self.language).as_ref().map(|(language, _)| language.clone())
    }
}

impl sw_attach::Texts for Scripting {
    fn script(&self, session: SessionId, script: ScriptId) -> Option<ScriptTextOwned> {
        Self::script(self, session, script)
    }

    fn language(&self) -> Option<Arc<dyn Language>> {
        Self::language(self)
    }
}

/// The `scripts` area, as the app `H` serves it.
pub struct ScriptsArea<'a, H> {
    host: &'a Arc<H>,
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
struct Ready<H: ScriptHost> {
    /// The caller's when the run was asked for. The caller may attach to another one while the script is checked.
    session: Arc<H::Session>,
    /// The project it held then.
    project: ProjectKey,
    text: ScriptTextOwned,
    table: Table,
    trust: Trust,
    safe: Vec<Safe>,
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

impl<'a, H: ScriptHost> ScriptsArea<'a, H> {
    /// The area on `host`.
    pub fn new(host: &'a Arc<H>) -> Self {
        Self { host }
    }

    fn language(&self) -> Result<(Arc<dyn Language>, ScriptsSettings), Error> {
        locked(&self.host.scripting().language).clone().ok_or_else(|| Error::unavailable(NO_LANGUAGE))
    }

    /// The caller's session, its scripts as its project holds them now. Refused without a language.
    async fn here(&self, cx: &CallContext) -> Result<Arc<H::Session>, Error> {
        self.language()?;
        self.read(cx).await
    }

    /// The same without a language too: a project keeps its scripts in an app that runs none.
    async fn read(&self, cx: &CallContext) -> Result<Arc<H::Session>, Error> {
        texts::read_lists(&**self.host).await?;
        let session = self.host.session_of(cx)?;
        texts::follow(&**self.host, &session);
        Ok(session)
    }

    /// The scripts of the caller's session, each with the bytes of its text: entries of the project's data (DATA-1).
    pub async fn sized(&self, cx: &CallContext) -> Result<Vec<(ScriptInfoOwned, Count<Byte, u64>)>, Error> {
        let session = self.read(cx).await?;
        let mut texts = locked(&self.host.scripting().texts);
        let (store, known) = texts.read(session.id());
        let listed = store.list(known).into_inner().into_iter();
        Ok(listed
            .map(|info| {
                let size = store.size_of(info.script);
                (info, size)
            })
            .collect())
    }

    /// Puts scripts of an older version at their paths, and `beside` with them, in one entry of the caller of `cx`. They keep
    /// their numbers and get no rights: each waits, or shows what it does, as a script that came with a project. It answers
    /// how many it put: as many as one entry holds, the rest at the next call.
    ///
    /// # Errors
    ///
    /// Nothing is put then: what the project refused.
    pub async fn bring_in_old(&self, cx: &CallContext, beside: Option<PathEditOwned>) -> Reply<Count<Item, u32>> {
        let session = self.read(cx).await?;
        let plan = |store: &Store| {
            let mut left = BROUGHT_IN_MAX;
            let mut scripts = store.old();
            scripts.retain(|(_, script)| {
                left = left.saturating_sub(script.text.len());
                left > 0
            });
            Ok(Write::BringIn(scripts, beside.clone()))
        };
        if beside.is_none() && locked(&self.host.scripting().texts).read(session.id()).0.old().is_empty() {
            return Ok(Count::new(0));
        }
        let (write, _) = texts::change(&**self.host, cx, &session, plan)?;
        let Write::BringIn(scripts, _) = write else {
            return Err(Error::internal("scripts were to be brought in and something else was written").into());
        };
        Ok(Count::new(u32::try_from(scripts.len()).unwrap_or(u32::MAX)))
    }

    /// `script` of `session`.
    fn text(&self, session: &H::Session, script: ScriptId) -> Reply<Read> {
        let mut texts = locked(&self.host.scripting().texts);
        let (store, known) = texts.read(session.id());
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
        let (write, is_learned) = texts::change(&**self.host, cx, &session, |store| plan(store).map(Write::Text))?;
        let (Write::Text(put) | Write::Name(put)) = write else {
            return Err(Error::internal("a text was planned and something else written").into());
        };
        let made = (ScriptId(put.value.id), ScriptRevision(put.value.revision));
        if is_learned {
            texts::remember(&**self.host, List::Known, &[put.value.text.into_inner()]).await;
        }
        Ok(made)
    }

    fn session(&self, cx: &CallContext) -> Result<SessionId, Error> {
        self.host.session_of(cx).map(|session| session.id())
    }

    fn caller(&self, cx: &CallContext) -> Result<ActorInfoOwned, Error> {
        self.host.actors().me(connection(cx)).map_err(|error| Error::denied(error.to_string()))
    }

    fn actor(&self, cx: &CallContext) -> Result<ActorId, Error> {
        self.caller(cx).map(|caller| caller.id)
    }

    /// `run`, when it is one of the caller's session that the caller sees.
    fn run_of(&self, cx: &CallContext, run: ScriptRunId) -> Reply<ScriptRunId> {
        let session = self.session(cx)?;
        let seen = self.host.actors().seen_by(connection(cx));
        let is_here = self
            .host
            .scripting()
            .runs
            .of(run)
            .is_some_and(|of| of.session == session && seen.has(of.started_by));
        if is_here {
            Ok(run)
        } else {
            Err(CallError::Api(ScriptsError::UnknownRun))
        }
    }

    /// The commands there are for the caller, and what a check finds in `text` with them.
    async fn checked(&self, cx: &CallContext, language: &Arc<dyn Language>, text: &ScriptTextOwned) -> Result<(Table, Checked), Error> {
        let table = self.host.api(connection(cx)).table().await?;
        let checked = checked(&**self.host, language, text, table).await?;
        // the project may have closed while its script was checked
        self.host.session_of(cx)?;
        let (table, mut checked) = checked;
        safe::within_rights(&**self.host, connection(cx), &table, &mut checked);
        Ok((table, checked))
    }

    /// The program `spec` names, checked, with what its starter lets it do.
    async fn ready(&self, cx: &CallContext, spec: &ScriptRunSpec) -> Reply<Ready<H>> {
        let (language, settings) = self.language()?;
        let session = self.here(cx).await?;
        let project = session.key();
        let Read { text, .. } = self.text(&session, spec.script)?;
        if text.info.is_old {
            return Err(CallError::Api(ScriptsError::Old));
        }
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
        Ok(Ready {
            session,
            project,
            text,
            table,
            trust,
            safe: checked.safe,
            language,
            settings,
            seen,
        })
    }

    /// Whether the person who starts the script `text` saw what it does, `listed`; refuses while they did not. A list
    /// that changed since they saw it is another one. `None` for an agent: it is asked at each call instead, and what
    /// it says about the list counts for nothing.
    fn seen(
        &self,
        cx: &CallContext,
        (session, text): (&H::Session, &ScriptTextOwned),
        (spec, confirm): (&ScriptRunSpec, ConfirmScript),
        listed: BTreeSet<String>,
    ) -> Reply<Option<Seen>> {
        if self.caller(cx)?.kind != ActorKind::Person {
            return Ok(None);
        }
        let was_seen = locked(&self.host.scripting().texts).saw(session.id(), text, &listed);
        let was_seen = was_seen.map_err(CallError::Api)?;
        let is_seen = spec.seen == Some(texts::list_id(&text.text, &listed)) || was_seen;
        if confirm == ConfirmScript::WhenNew && !is_seen {
            return Err(CallError::Api(ScriptsError::Unseen));
        }
        Ok(Some(Seen { listed, is_seen, is_new: is_seen && !was_seen }))
    }

    /// Notes that the person's run of `text` started, whose list they saw as `seen` says: its text is known on this PC,
    /// and what agents wrote in it is no news any more.
    async fn note_started(&self, session: &H::Session, text: &ScriptTextOwned, Seen { listed, is_seen, is_new }: Seen) {
        let is_known = {
            let mut texts = locked(&self.host.scripting().texts);
            texts.runs(session.id(), text, is_seen.then_some(&listed));
            texts.knows(&text.text)
        };
        if !is_known {
            texts::remember(&**self.host, List::Known, &[text.text.to_string()]).await;
        }
        if is_new {
            texts::remember(&**self.host, List::Seen, &[texts::with_list(&text.text, &listed)]).await;
        }
        let ran = locked(&self.host.scripting().texts).ran(&Place::of(session), text.info.script, &listed);
        texts::remember(&**self.host, List::Ran, &ran).await;
    }

    /// Lets the analysis, decoder or look `text`, which came with a project, run by itself from now on, when the person asks
    /// to run it. Nobody else ends its wait.
    async fn allow(&self, cx: &CallContext, session: &Arc<H::Session>, text: ScriptTextOwned) -> Result<(), Error> {
        let caller = self.caller(cx)?;
        if caller.kind != ActorKind::Person || !text.info.waits {
            return Ok(());
        }
        texts::remember(&**self.host, List::Known, &[text.text.into_inner()]).await;
        texts::tell(&**self.host, session, caller.id, [text.info.script]);
        Ok(())
    }

    /// Joins the script `name` as an actor of its own that works in `project`, for the caller of `cx`.
    fn join(&self, cx: &CallContext, project: ProjectKey, (name, trust): (&str, Trust)) -> Result<(ScriptConnection<H>, ActorId), Error> {
        let of = connection(cx);
        let taken = self.host.actors().connections();
        let free = (SCRIPTS_FIRST..SCRIPTS_FIRST + SCRIPTS_NUMBERS).map(Connection).find(|free| !taken.contains(free));
        let connection = free.ok_or_else(|| Error::unavailable("no connection is free for another script"))?;
        self.host.seat_script((connection, of), project, || {
            let joined = self.host.actors().join_script(connection, of, (name, trust), self.host.clock().now());
            let actor = joined.map_err(|error| Error::denied(error.to_string()))?;
            Ok((ScriptConnection { host: Arc::clone(self.host), caller: connection }, actor))
        })
    }
}

impl<H: ScriptHost> sw_script_api::Scripts for ScriptsArea<'_, H> {
    async fn list(&self, cx: &CallContext) -> Reply<MaxLen<Vec<ScriptInfoOwned>, SCRIPTS_MAX>> {
        let session = self.read(cx).await?;
        let mut texts = locked(&self.host.scripting().texts);
        let (store, known) = texts.read(session.id());
        Ok(store.list(known))
    }

    async fn get(&self, cx: &CallContext, script: ScriptId) -> Reply<ScriptTextOwned> {
        let session = self.here(cx).await?;
        self.text(&session, script).map(|read| read.text)
    }

    async fn create(&self, cx: &CallContext, script: NewScriptOwned) -> Reply<ScriptId> {
        let purpose = store::purpose(script.used_as).ok_or_else(|| invalid(0, "this version does not know this use of a script"))?;
        names::check(&script.name).map_err(|why| invalid(0, &why))?;
        let plan = |store: &Store| store.created(script.name.clone(), purpose, script.text.clone());
        self.write_text(cx, plan).await.map(|(script, _)| script)
    }

    async fn edit(&self, cx: &CallContext, script: ScriptId, base: ScriptRevision, change: TextChangeOwned) -> Reply<ScriptRevision> {
        let plan = |store: &Store| store.edited(script, base, &change);
        self.write_text(cx, plan).await.map(|(_, revision)| revision)
    }

    async fn rename(&self, cx: &CallContext, script: ScriptId, name: MaxLen<String, SCRIPT_NAME_MAX>) -> Reply<()> {
        names::check(&name).map_err(|why| invalid(1, &why))?;
        let session = self.here(cx).await?;
        texts::change(&**self.host, cx, &session, |store| store.renamed(script, name.clone()).map(Write::Name)).map(drop)
    }

    async fn remove(&self, cx: &CallContext, script: ScriptId) -> Reply<()> {
        let session = self.here(cx).await?;
        let runs = self.host.scripting().runs.list(session.id());
        if runs.iter().any(|run| run.script == script && run.ended.is_none()) {
            return Err(CallError::Api(ScriptsError::Runs));
        }
        texts::change(&**self.host, cx, &session, |store| store.to_remove(script).map(Write::Remove)).map(drop)
    }

    async fn check(&self, cx: &CallContext, script: ScriptId) -> Reply<CheckReportOwned> {
        let (language, _) = self.language()?;
        let session = self.here(cx).await?;
        let Read { text, lines, by_agents } = self.text(&session, script)?;
        if text.info.is_old {
            return Err(CallError::Api(ScriptsError::Old));
        }
        let (_, mut checked) = self.checked(cx, &language, &text).await?;
        check::by_agents(&mut checked, by_agents);
        let (listed, place) = (listed(&checked.calls), Place::of(&*session));
        let (is_seen, new) = {
            let mut texts = locked(&self.host.scripting().texts);
            let is_seen = texts.saw(session.id(), &text, &listed).map_err(CallError::Api)?;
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
            ScriptRunOn::Demo => return self.host.run_on_demo(cx, spec).await,
            ScriptRunOn::Unknown(_) => return Err(invalid(0, "this version does not know what to run it on")),
        }
        let started_by = self.actor(cx)?;
        let ready = self.ready(cx, &spec).await?;
        let session = ready.session;
        let (held, actor) = self.join(cx, ready.project, (actor_name(&ready.text.info.name), ready.trust))?;
        let new = NewRun {
            of: RunOf {
                session: session.id(),
                script: spec.script,
                revision: spec.revision,
                used_as: ready.text.info.used_as,
                actor,
                started_by,
                on: ScriptRunOn::Session,
            },
            text: ready.text.text.to_string(),
            language: ready.language,
            api: self.host.api(held.caller),
            table: Arc::new(ready.table),
            time: Arc::new(ScriptTime(self.host.clock().clone())),
            limits: Limits::default(),
            at_end: ending::at_end(ready.settings.at_end),
            safe: ready.safe,
            cleans_up: Some(Arc::new(TakesBack(self.host.clone(), held.caller))),
            guards: self.host.guards(),
            output_folder: self.host.output_folder(),
            // dropped in this order: the end is told once the run's connection left
            keep: Box::new((held, Told::new(self.host, session.id()))),
        };
        match self.host.scripting().runs.start(new) {
            Ok(Started(run)) => {
                session.note(ChangeKind::Scripts);
                // its agent may have been stopped or have left before the run was in the list
                self.host.scripting().runs.stop_those_of(&self.host.actors().scripts_to_end());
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
        let seen = self.host.actors().seen_by(connection(cx));
        let mut runs = self.host.scripting().runs.list(self.session(cx)?).into_inner();
        runs.retain(|run| seen.has(run.started_by));
        Ok(MaxLen::new(runs).expect("no more than were listed"))
    }

    async fn status(&self, cx: &CallContext, run: ScriptRunId) -> Reply<ScriptRunOwned> {
        let run = self.run_of(cx, run)?;
        self.host.scripting().runs.status(run).ok_or(CallError::Api(ScriptsError::UnknownRun))
    }

    async fn stop(&self, cx: &CallContext, run: ScriptRunId) -> Reply<()> {
        let run = self.run_of(cx, run)?;
        known(self.host.scripting().runs.stop(run))
    }

    async fn pause(&self, cx: &CallContext, run: ScriptRunId, paused: bool) -> Reply<()> {
        let run = self.run_of(cx, run)?;
        known(self.host.scripting().runs.pause(run, paused))
    }

    async fn output(&self, cx: &CallContext, run: ScriptRunId, from: Index<Line, u32>, limit: u16) -> Reply<OutputPageOwned> {
        let run = self.run_of(cx, run)?;
        self.host.scripting().runs.output(run, from, limit).ok_or(CallError::Api(ScriptsError::UnknownRun))
    }

    async fn follow(
        &self,
        cx: &CallContext,
        run: ScriptRunId,
    ) -> Result<Result<((), ItemStream<ScriptRunEventOwned>), ScriptsError>, Error> {
        let followed = self.run_of(cx, run).ok().and_then(|run| self.host.scripting().runs.follow(run));
        Ok(followed.map(|follow| ((), events(follow))).ok_or(ScriptsError::UnknownRun))
    }

    async fn leave_on(&self, cx: &CallContext, path: MaxLen<String, PATH_MAX>) -> Reply<()> {
        if self.caller(cx)?.kind != ActorKind::Person {
            return Err(Error::denied("only the person says that something may stay on").into());
        }
        let session = self.host.session_of(cx)?;
        if self.host.scripting().runs.leave_on(session.id(), &path) {
            session.note(ChangeKind::Scripts);
        }
        Ok(())
    }

    async fn leave_unguarded(&self, cx: &CallContext, run: ScriptRunId) -> Reply<()> {
        if self.caller(cx)?.kind != ActorKind::Person {
            return Err(Error::denied("only the person says that outputs may go on without a host").into());
        }
        let run = self.run_of(cx, run)?;
        match self.host.scripting().runs.leave_unguarded(run).await {
            None => Err(CallError::Api(ScriptsError::UnknownRun)),
            Some(Ok(())) => Ok(()),
            // the run's output has the reason
            Some(Err(_)) => Err(CallError::Api(ScriptsError::NotLeft)),
        }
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
pub fn actor_name(name: &str) -> &str {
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
