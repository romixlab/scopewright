//! A run from the call that asks for it to its thread: the script read and checked, what its starter saw, its actor.

use super::entering::{Entering, Look, May, Prepared};
use super::running::{ScriptConnection, ScriptTime, TakesBack};
use super::texts::{self, List, Place};
use super::{Read, Reply, SCRIPTS_FIRST, SCRIPTS_NUMBERS, ScriptHost, ScriptedSession as _, ScriptsArea, Told, actor_name, ending};
use crate::listing::{listed, trust};
use std::collections::BTreeSet;
use std::sync::Arc;
use sw_actors::{Connection, FarText, ProjectKey, Trust};
use sw_api_types::{ActorId, ActorKind};
use sw_script::run::ReadyRun;
use sw_script::{Language, Limits, NewRun, RunOf, Safe, StartError, Started, Table, check};
use sw_script_api::{ScriptRunId, ScriptRunOn, ScriptRunSpec, ScriptTextOwned, ScriptUse, ScriptsError};
use sw_session_api::ChangeKind;
use sw_session_host::calls::connection;
use sw_session_host::lock::locked;
use sw_settings::{ConfirmScript, ScriptsSettings};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};

/// The name of the work that notes what the person let run.
const NOTE_TASK: &str = "sw-script-note";
/// Why a run that stood ready did not go on.
const ENDED: &str = "the script that stood ready ended before its time";

/// A script about to run, read and checked.
struct Ready<H: ScriptHost> {
    /// The caller's when the run was asked for. The caller may attach to another one while the script is checked.
    session: Arc<H::Session>,
    /// The project it held then.
    project: ProjectKey,
    text: ScriptTextOwned,
    /// The agent on another PC that wrote any of it.
    far: FarText,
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

/// What is left to do of a start once its run is let go.
struct Start<H: ScriptHost> {
    session: Arc<H::Session>,
    text: ScriptTextOwned,
    seen: Option<Seen>,
}

/// Why no run started, as the commands say it.
fn refused(error: StartError) -> CallError<ScriptsError> {
    match error {
        StartError::Full => CallError::Api(ScriptsError::Runs),
        error @ (StartError::Closing | StartError::Thread(_)) => Error::unavailable(error.to_string()).into(),
    }
}

/// Joins a script that comes with the app, called `name`, as an actor of its own that works in `project`, for the caller of
/// `cx`: its connection, which leaves when this drops, and the actor.
///
/// # Errors
///
/// When no connection is free, the caller may start no script, or the project closed.
pub fn join_shipped<H: ScriptHost>(
    host: &Arc<H>,
    cx: &CallContext,
    (project, name): (ProjectKey, &str),
) -> Result<(ScriptConnection<H>, ActorId), Error> {
    ScriptsArea::new(host).join(cx, project, (name, Trust::Every, FarText::Absent))
}

impl<H: ScriptHost> ScriptsArea<'_, H> {
    /// Runs the script `spec` names on the caller's session, for the caller of `cx`; `entering` for an entry of the timeline.
    pub(super) async fn launch(&self, cx: &CallContext, spec: ScriptRunSpec, entering: Option<Entering<'_>>) -> Reply<ScriptRunId> {
        let (may, joined) = entering.map_or((None, None), |entering| (entering.may, Some(entering.joined)));
        let (new, start) = self.new_run(cx, &spec, may).await?;
        if let Some(joined) = joined {
            joined(new.of.actor);
        }
        let Started(run) = self.host.scripting().runs.start(new).map_err(refused)?;
        self.tell_start(&start.session);
        if let Some(seen) = start.seen {
            self.note_started(&start.session, &start.text, seen).await;
        }
        Ok(run)
    }

    /// Starts the process of the script `spec` names for the caller of `cx`, held until [Prepared::go]. Its starter is not
    /// asked here whether it may run: who lets it go asks that.
    pub(super) async fn stand_ready(&self, cx: &CallContext, spec: ScriptRunSpec) -> Reply<Prepared> {
        let mut read = None;
        let may: May<'_> = Box::new(|look: &Look| {
            read = Some(look.clone());
            true
        });
        let (new, start) = self.new_run(cx, &spec, Some(may)).await?;
        let look = read.ok_or_else(|| Error::internal("a script was made ready unread"))?;
        let actor = new.of.actor;
        let ready = self.host.scripting().runs.make_ready(new).map_err(refused)?;
        // as after a start: whoever plays may have been stopped or have left before the run was in the list
        self.stop_the_left();
        let host = Arc::clone(self.host);
        let go = move || ScriptsArea::new(&host).let_go(&spec, ready, start);
        Ok(Prepared::new((look, actor), Box::new(go)))
    }

    /// Lets the run `ready` of the script `spec` names go, when that is still as it was.
    fn let_go(&self, spec: &ScriptRunSpec, ready: ReadyRun, Start { session, text, seen }: Start<H>) -> Reply<ScriptRunId> {
        texts::follow(&**self.host, &session);
        let now = self.text(&session, spec.script)?.text.info;
        super::check_is(&now, spec.revision).map_err(CallError::Api)?;
        let run = ready.go().ok_or_else(|| Error::unavailable(ENDED))?;
        self.tell_start(&session);
        if let Some(seen) = seen {
            let host = Arc::clone(self.host);
            let work = async move { ScriptsArea::new(&host).note_started(&session, &text, seen).await };
            // without a task the text stays as new as it was: the person is asked about it once more
            self.host.tasks().spawn(NOTE_TASK, Box::pin(work)).ok();
        }
        Ok(run)
    }

    /// Tells `session` that a run of it started.
    fn tell_start(&self, session: &H::Session) {
        session.note(ChangeKind::Scripts);
        // its agent may have been stopped or have left before the run was in the list
        self.stop_the_left();
    }

    /// Stops the runs whose starter was stopped or left.
    fn stop_the_left(&self) {
        self.host.scripting().runs.stop_those_of(&self.host.actors().scripts_to_end());
    }

    /// All the run of the script `spec` names starts with, its actor joined, for the caller of `cx`.
    async fn new_run(&self, cx: &CallContext, spec: &ScriptRunSpec, may: Option<May<'_>>) -> Reply<(NewRun, Start<H>)> {
        let started_by = self.actor(cx)?;
        let ready = self.ready(cx, spec, may).await?;
        let session = ready.session;
        let (held, actor) = self.join(cx, ready.project, (actor_name(&ready.text.info.name), ready.trust, ready.far))?;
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
            pace: None,
            output_folder: self.host.output_folder(),
            // dropped in this order: the end is told once the run's connection left
            keep: Box::new((held, Told::new(self.host, session.id()))),
        };
        let start = Start { session, text: ready.text, seen: ready.seen };
        Ok((new, start))
    }

    /// The program `spec` names, checked, with what its starter lets it do.
    async fn ready(&self, cx: &CallContext, spec: &ScriptRunSpec, may: Option<May<'_>>) -> Reply<Ready<H>> {
        let (language, settings) = self.language()?;
        let session = self.here(cx).await?;
        let project = session.key();
        let Read { text, far, .. } = self.text(&session, spec.script)?;
        super::check_is(&text.info, spec.revision).map_err(CallError::Api)?;
        let (table, checked) = self.checked(cx, &language, &text).await?;
        if let Some(error) = check::first_error(&checked) {
            return Err(CallError::Api(ScriptsError::Faulty { at: error.at }));
        }
        if text.info.used_as != ScriptUse::Program {
            return Err(self.not_a_program(cx, &session, text).await);
        }
        let is_agreed = may.is_some();
        if may.is_some_and(|may| !may(&Look::of(&**self.host, &text, &checked))) {
            return Err(CallError::Api(ScriptsError::Unseen));
        }
        let seen = self.seen(cx, (&session, &text), (spec, settings.confirm, is_agreed), listed(&checked.calls))?;
        let trust = trust(settings.confirm, &checked.calls);
        Ok(Ready {
            session,
            project,
            text,
            far,
            table,
            trust,
            safe: checked.safe,
            language,
            settings,
            seen,
        })
    }

    /// The answer to a run of `text`, which is no program: one that waits may run by itself from now on.
    async fn not_a_program(&self, cx: &CallContext, session: &Arc<H::Session>, text: ScriptTextOwned) -> CallError<ScriptsError> {
        let allowed = self.allow(cx, session, text).await;
        allowed.map_or_else(CallError::from, |()| CallError::Api(ScriptsError::NotAProgram))
    }

    /// Whether the person who starts the script `text` saw what it does, `listed`; refuses while they did not. A list
    /// that changed since they saw it is another one; with `is_agreed` they saw it among those of the timeline's
    /// entries. `None` for an agent: it is asked at each call instead, and what it says about the list counts for nothing.
    fn seen(
        &self,
        cx: &CallContext,
        (session, text): (&H::Session, &ScriptTextOwned),
        (spec, confirm, is_agreed): (&ScriptRunSpec, ConfirmScript, bool),
        listed: BTreeSet<String>,
    ) -> Reply<Option<Seen>> {
        if self.caller(cx)?.kind != ActorKind::Person {
            return Ok(None);
        }
        let was_seen = locked(&self.host.scripting().texts).saw(session.id(), text, &listed);
        let was_seen = was_seen.map_err(CallError::Api)?;
        let is_seen = is_agreed || spec.seen == Some(texts::list_id(&text.text, &listed)) || was_seen;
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

    /// Joins the script `name` as an actor of its own that works in `project`, for the caller of `cx`; its text holds `far`.
    fn join(
        &self,
        cx: &CallContext,
        project: ProjectKey,
        (name, trust, far): (&str, Trust, FarText),
    ) -> Result<(ScriptConnection<H>, ActorId), Error> {
        let of = connection(cx);
        let taken = self.host.actors().connections();
        let free = (SCRIPTS_FIRST..SCRIPTS_FIRST + SCRIPTS_NUMBERS).map(Connection).find(|free| !taken.contains(free));
        let connection = free.ok_or_else(|| Error::unavailable("no connection is free for another script"))?;
        self.host.seat_script((connection, of), project, || {
            let joined = self.host.actors().join_script(connection, of, (name, trust), self.host.clock().now());
            let actor = joined.map_err(|error| Error::denied(error.to_string()))?;
            self.host.actors().holds_far_text(connection, far);
            Ok((ScriptConnection { host: Arc::clone(self.host), caller: connection }, actor))
        })
    }
}
