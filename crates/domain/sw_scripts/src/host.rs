//! What the scripts need of the app that serves them.

use super::{Reply, Scripting};
use std::path::PathBuf;
use std::sync::{Arc, MutexGuard};
use sw_actors::{Actors, Connection, ProjectKey};
use sw_api_types::{ActorId, EntryRef, SessionId};
use sw_script::{Api, Guards};
use sw_script_api::{ScriptId, ScriptRunId, ScriptRunSpec, ScriptsError};
use sw_session::{Editor, ItemError, Tapes};
use sw_session_api::{ChangeKind, SessionInfoOwned};
use sw_session_host::{Clock, Tasks};
use wire_weaver::CallContext;
use wire_weaver::call::Error;

/// A session whose project holds scripts.
pub trait ScriptedSession: Send + Sync + 'static {
    /// Its number.
    fn id(&self) -> SessionId;

    /// The project it holds now.
    fn key(&self) -> ProjectKey;

    /// Its record, which names it while its project has no file.
    fn record(&self) -> [u8; 16];

    /// How many times its tapes moved to another store.
    fn stores(&self) -> u64;

    /// Whether it ended with its process.
    fn has_left(&self) -> bool;

    /// What `session.list` shows of it.
    fn info(&self) -> SessionInfoOwned;

    /// Its tapes, held for as long as the guard lives.
    fn tapes(&self) -> MutexGuard<'_, Tapes>;

    /// Notes that `what` changed, for the callers that follow the session's changes.
    fn note(&self, what: ChangeKind);

    /// Runs `edit` as the caller of `cx`, and notes the entry it made. `refused` gives the answer to an error the
    /// commands have a variant for.
    ///
    /// # Errors
    ///
    /// What `edit` was refused for, and a caller who is no actor.
    fn edit_scripts(
        &self,
        cx: &CallContext,
        edit: impl FnOnce(&mut Tapes, Editor<'_>) -> Result<EntryRef, ItemError>,
        refused: impl FnOnce(&ItemError) -> Option<ScriptsError>,
    ) -> Reply<EntryRef>;
}

/// What the scripts need of the app that serves them.
pub trait ScriptHost: Send + Sync + 'static {
    /// The app's sessions.
    type Session: ScriptedSession;

    /// `scripts.entries`, as the app serves it (SCR-13).
    type Entries<'a>: sw_script_api::Entries
    where
        Self: 'a;

    /// `scripts.start`, as the app serves it.
    type Start<'a>: sw_script_api::Start
    where
        Self: 'a;

    /// The entries of the timeline.
    fn entries(self: &Arc<Self>) -> Self::Entries<'_>;

    /// The start page's script.
    fn start_page(self: &Arc<Self>) -> Self::Start<'_>;

    /// The scripts of the app's sessions, what runs them, and their runs.
    fn scripting(&self) -> &Scripting;

    /// Who calls, and what each may do.
    fn actors(&self) -> &Arc<Actors>;

    /// The clock a run waits on.
    fn clock(&self) -> &Arc<dyn Clock>;

    /// Where work runs that blocks.
    fn tasks(&self) -> &Arc<dyn Tasks>;

    /// The open sessions, oldest first.
    fn sessions(&self) -> Vec<Arc<Self::Session>>;

    /// Session `id`; `None` once it closed.
    fn session(&self, id: SessionId) -> Option<Arc<Self::Session>>;

    /// The session the caller of `cx` acts on.
    ///
    /// # Errors
    ///
    /// When the caller has none.
    fn session_of(&self, cx: &CallContext) -> Result<Arc<Self::Session>, Error>;

    /// The commands by path, as the caller on `caller` reaches them.
    fn api(self: &Arc<Self>, caller: Connection) -> Api;

    /// Seats the script that `join` joins on `script.0` where its starter on `script.1` sits, and lets it work in
    /// `project`. The starter's seat is read before `join` runs: the script never acts without its starter's bounds.
    ///
    /// # Errors
    ///
    /// That of `join`, and when `project` closed; what `join` gave is dropped then.
    fn seat_script<T>(
        &self,
        script: (Connection, Connection),
        project: ProjectKey,
        join: impl FnOnce() -> Result<(T, ActorId), Error>,
    ) -> Result<(T, ActorId), Error>;

    /// Runs the script `spec` names on the demo, for the caller of `cx`.
    fn run_on_demo(self: &Arc<Self>, cx: &CallContext, spec: ScriptRunSpec) -> impl Future<Output = Reply<ScriptRunId>> + Send;

    /// The role of the device mounted at `at`, and the hub's key of the device it has or had last.
    fn device_at(&self, at: u32) -> Option<(String, Option<String>)>;

    /// What holds the levels of the devices a script writes (SCR-10); `None` where no device guards its outputs.
    fn guards(self: &Arc<Self>) -> Option<Arc<dyn Guards>>;

    /// Tells the analyses and decoders of `session` that the text of `script` changed, went, or may run now.
    fn text_changed(&self, session: &Arc<Self::Session>, actor: ActorId, script: ScriptId);

    /// The folder of what is known of scripts on this PC; `None` for an app without folders.
    fn library(&self) -> Option<PathBuf>;

    /// Where a script's output goes that is no longer kept in memory; `None` for sessions in memory.
    fn output_folder(&self) -> Option<PathBuf>;
}
