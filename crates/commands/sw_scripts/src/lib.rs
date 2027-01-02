//! `scripts`: the scripts of each session, their check and their runs (SCR-1).
//!
//! The language is given by [Scripting::use_language]; without one every command is refused, saying so. A run gets a
//! connection of its own, on which its calls pass the gate as an actor of kind tool with the rights of its starter.
//!
//! Who may run what:
//!
//! - The person sees what a program does before its first run, and again when the list grew or an agent changed the
//!   text (`ScriptsArea::seen`).
//! - An agent runs a program with its own permissions. Whether it says that the list was seen changes nothing.
//! - An analysis and a decoder run by themselves when their input grows, a look when its track is on the screen. One that came with a project waits until the
//!   person asks to run it here; no agent and no script ends that wait. Once the app met a script from elsewhere, what
//!   an agent writes waits too: it may be that script under another name.

mod agreed;
mod drafts;
mod ending;
mod entering;
mod far;
mod host;
mod listing;
mod marks;
mod names;
mod running;
mod safe;
mod starting;
mod taken;
mod texts;

pub use drafts::keep_draft;
#[cfg(not(target_arch = "wasm32"))]
pub use ending::at_quit;
pub use ending::{ScriptsEnd, StaysOn, acted, closed, end_all, end_of, left_by, left_on, running, take_left_on};
pub use entering::{Entering, Look, Prepared};
pub use host::{ScriptHost, ScriptedSession};
pub use running::{ScriptConnection, Told};
pub use starting::join_shipped;
pub use sw_script::ScriptDraft;
pub use taken::{Over, Taken};
#[cfg(not(target_arch = "wasm32"))]
pub use texts::opened;
pub use texts::project_changed;

use listing::{is_new, listed, writer_of};
use std::sync::{Arc, Mutex};
use sw_actors::FarText;
use sw_api_types::{ActorId, ActorInfoOwned, ActorKind, PATH_MAX, SessionId};
use sw_script::{Checked, Follow, Language, Named, Runs, Store, Table, check, store};
use sw_script_api::{
    CheckReportOwned, FarTextsInfo, NewScriptOwned, OutputPageOwned, RUNS_KEPT_MAX, SCRIPT_NAME_MAX, SCRIPTS_MAX, ScriptId,
    ScriptInfoOwned, ScriptRevision, ScriptRunEventOwned, ScriptRunId, ScriptRunOn, ScriptRunOwned, ScriptRunSpec, ScriptTextOwned,
    ScriptUse, ScriptsError, TextChangeOwned,
};
use sw_session_api::ChangeKind;
use sw_session_host::calls::{connection, invalid};
use sw_session_host::host::blocking;
use sw_session_host::lock::locked;
use sw_settings::ScriptsSettings;
use texts::{List, Place, Texts, Write};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error, ItemStream};
use ww_api::prelude::MaxLen;
use ww_si::units::{Byte, Line};
use ww_si::{Count, Index};

/// The first connection number of a script: above the views' that ask (`asking`), below the tabs' (`tabs`).
const SCRIPTS_FIRST: u32 = (1 << 14) + (1 << 13) + (1 << 12);
/// The numbers for scripts: more than run at once, since a run's connection leaves after its end is told.
const SCRIPTS_NUMBERS: u32 = 64;

/// What a run is called whose script has a blank name: one of a project from elsewhere.
const NAMELESS: &str = "script";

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
    checked_text(host, language, (text.text.to_string(), text.info.used_as), table).await
}

/// Checks the text `text.0`, used as `text.1`, which no project has to hold, as [checked] does.
///
/// # Errors
///
/// Those of [checked].
pub async fn checked_text<H: ScriptHost>(
    host: &H,
    language: &Arc<dyn Language>,
    (text, used_as): (String, ScriptUse),
    table: Table,
) -> Result<(Table, Checked), Error> {
    let language = Arc::clone(language);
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
    /// The agent on another PC that wrote any of it.
    far: FarText,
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
        texts::remember_far(&**self.host).await;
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

    /// `script` of `session`.
    fn text(&self, session: &H::Session, script: ScriptId) -> Reply<Read> {
        let mut texts = locked(&self.host.scripting().texts);
        let (store, known) = texts.read(session.id());
        let text = store.get(script, known).map_err(CallError::Api)?;
        let lines = store.lines(script).map_err(CallError::Api)?.to_vec();
        let by_agents = store.by_agents(script).map_err(CallError::Api)?;
        let far = store.far(script).map_err(CallError::Api)?;
        Ok(Read { text, lines, by_agents, far })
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
        texts::remember_far(&**self.host).await;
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

    /// Refuses a caller that is no person, with `why`. The gate refuses it before; this holds without one too.
    fn for_person(&self, cx: &CallContext, why: &'static str) -> Result<(), Error> {
        if self.caller(cx)?.kind == ActorKind::Person {
            Ok(())
        } else {
            Err(Error::denied(why))
        }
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
}

/// Refuses to run a script of an older version, and one that is not at `revision` any more.
fn check_is(info: &ScriptInfoOwned, revision: ScriptRevision) -> Result<(), ScriptsError> {
    if info.is_old {
        return Err(ScriptsError::Old);
    }
    if info.revision != revision {
        return Err(ScriptsError::Changed { now: info.revision });
    }
    Ok(())
}

impl<H: ScriptHost> sw_script_api::Scripts for ScriptsArea<'_, H> {
    type Entries<'a>
        = H::Entries<'a>
    where
        Self: 'a;
    type Start<'a>
        = H::Start<'a>
    where
        Self: 'a;

    fn entries(&self) -> H::Entries<'_> {
        self.host.entries()
    }

    fn start(&self) -> H::Start<'_> {
        self.host.start_page()
    }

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
        let Read { text, lines, by_agents, .. } = self.text(&session, script)?;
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
            ScriptRunOn::Session => self.launch(cx, spec, None).await,
            ScriptRunOn::Demo => self.host.run_on_demo(cx, spec).await,
            ScriptRunOn::Unknown(_) => Err(invalid(0, "this version does not know what to run it on")),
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
        self.for_person(cx, "only the person says that outputs may go on without a host")?;
        let run = self.run_of(cx, run)?;
        match self.host.scripting().runs.leave_unguarded(run).await {
            None => Err(CallError::Api(ScriptsError::UnknownRun)),
            Some(Ok(())) => Ok(()),
            // the run's output has the reason
            Some(Err(_)) => Err(CallError::Api(ScriptsError::NotLeft)),
        }
    }

    async fn far_texts(&self, cx: &CallContext) -> Reply<FarTextsInfo> {
        self.for_person(cx, "only the person sees which scripts hold text of an agent on another PC")?;
        Ok(far::info(&**self.host).await?)
    }

    async fn clear_far_texts(&self, cx: &CallContext) -> Reply<()> {
        self.for_person(cx, "only the person takes the mark off the scripts of agents on other PCs")?;
        Ok(far::clear(&**self.host).await?)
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
