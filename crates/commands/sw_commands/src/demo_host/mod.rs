//! What the demos and the start page need of the process and its sessions (PLAT-60, SCR-13), and how the app's own windows play a
//! start page.

#[cfg(test)]
mod fill_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod stage_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod tried_tests;

use crate::commands::Commands;
use crate::edits::Args;
use crate::limits::{self, Limits};
use crate::process::Process;
use crate::state::{Common, Session};
use crate::{attaching, making, memory};
use core::num::NonZeroUsize;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, OnceLock, Weak};
use sw_actors::{Actors, Connection};
use sw_api::{Caller, ScopewrightByPath};
use sw_api_types::{EntryRef, SESSION_NAME_MAX, SessionId, SessionTime};
use sw_demo_commands::{DemoHost, DemoSession, STAGE_DATA_MAX, Stays};
use sw_script_track::{StartKeeper, Tried};
use sw_session::{Editor, ItemError, Tapes};
use sw_session_api::SessionError;
use sw_session_clock::SessionClock;
use sw_session_host::calls::connection;
use sw_session_host::lock::locked;
use sw_session_host::{ProjectSettings, Tasks};
use sw_settings::{MemoryFull, SessionSettings};
use wire_weaver::CallContext;
use wire_weaver::by_path::ByPath;
use wire_weaver::call::CallError;
use wire_weaver::slot::MountBackend;
use ww_api::prelude::MaxLen;
use ww_si::{Count, Secs};

/// What a session command answers.
type Reply<T> = Result<T, CallError<SessionError>>;

/// What the stage of a start page does.
pub type StageState = sw_demo_commands::StageState<Process>;
/// The session a pass of a start page plays on.
pub type StageShown = sw_demo_commands::StageShown<Process>;
/// The tiles of the stage of a start page.
pub type StageDesk = sw_demo_commands::StageDesk<Process>;
/// Plays a start page until it drops.
pub type StartStage = sw_demo_commands::StartStage<Process>;

impl DemoSession for Session {
    fn actors(&self) -> &Arc<Actors> {
        &self.actors
    }

    fn is_demo(&self) -> &AtomicBool {
        &self.is_demo
    }

    fn tour_from(&self) -> &OnceLock<SessionTime> {
        &self.tour_from
    }

    fn dongle(&self) -> &Mutex<Option<Arc<Stays>>> {
        &self.demo
    }

    fn edit(&self, cx: &CallContext, edit: impl FnOnce(&mut Tapes, Editor<'_>) -> Result<EntryRef, ItemError>) -> Reply<()> {
        Self::edit(self, cx, Args::FIRST, edit, |_| None).map(drop)
    }
}

impl DemoHost for Process {
    type Commands = Commands;

    fn commands(self: &Arc<Self>, caller: Connection) -> Commands {
        Commands { process: Arc::clone(self), caller, project: None }
    }

    fn by_path(self: &Arc<Self>, caller: Connection) -> Arc<dyn ByPath> {
        let served = self.commands(caller).served();
        Arc::new(ScopewrightByPath::<crate::served::Served>::new(served).with_api(crate::commands::api()))
    }

    fn caller_on(self: &Arc<Self>, caller: Connection) -> Caller {
        self.commands(caller).caller()
    }

    fn settings(&self) -> &Arc<Mutex<ProjectSettings>> {
        &self.settings
    }

    fn staying(&self) -> &Mutex<Option<Weak<Stays>>> {
        &self.demo
    }

    fn session_id_of(&self, caller: Connection) -> SessionId {
        self.with_sessions(|sessions| sessions.id_of(caller))
    }

    fn leaving(&self, cx: &CallContext) -> Option<Arc<Session>> {
        attaching::leaving(self, cx)
    }

    fn make(&self, cx: &CallContext, name: MaxLen<String, SESSION_NAME_MAX>) -> Reply<Arc<Session>> {
        making::make((self, cx), name, |record| making::untitled(self, record))
    }

    fn made_by(&self, cx: &CallContext, session: &Session) {
        session.set_maker(self.actors.arrival(connection(cx)));
    }

    fn remove(&self, id: SessionId) {
        drop(Self::remove(self, id));
    }

    fn enter(&self, cx: &CallContext, id: SessionId) -> Reply<()> {
        attaching::enter(self, cx, id)
    }

    fn replace_empty(&self, left: Option<Arc<Session>>, id: SessionId) {
        making::replace_empty(self, left, id);
    }

    fn script_output(&self) -> Option<PathBuf> {
        Self::script_output(self)
    }

    fn apart(&self, actors: Arc<Actors>, (sessions_max, open_max): (NonZeroUsize, NonZeroUsize)) -> Result<Arc<Self>, String> {
        let limits = shared(&locked(&self.limits), sessions_max);
        let commands = Commands::within(actors, self.clock.clone(), self.tasks.clone(), self.record, limits);
        let commands = commands.map_err(|error| error.to_string())?;
        commands.use_session_settings(SessionSettings { open_max, ..*locked(&self.tape_settings) });
        Ok(commands.process)
    }

    fn stage(&self, actors: Arc<Actors>, tasks: Arc<dyn Tasks>, name: &str) -> Result<Arc<Self>, String> {
        let limits = of_stage(&locked(&self.limits));
        let common = Common::new(actors, self.clock.clone(), tasks, limits);
        let record = self.record;
        let id: SessionId = self.start_desk.next_stage();
        let clock = SessionClock::new(record, self.clock.wall_zero());
        let captures = limits::store(&limits, record, clock).map_err(|error| error.to_string())?;
        let name = MaxLen::new(name.to_owned()).expect("the name is short");
        let first = Session::new(common.clone(), (id, name), Tapes::new(captures, record), record, None);
        first.ensure_colour(&[]);
        let process = Self::new(&common, record, first);
        memory::keep(&process.focused());
        // a filter of CAN frames reads their identifiers with them
        let snapshots = *locked(&self.snapshots);
        *locked(&process.snapshots) = snapshots;
        Ok(process)
    }

    fn mount(self: &Arc<Self>, role: &str, backend: Arc<dyn MountBackend>) -> Result<(), String> {
        let mounted = self.commands(Connection::LOCAL).mount(role, backend);
        mounted.map(drop).map_err(|error| error.to_string())
    }

    fn quit(&self) {
        crate::quitting::quit(self);
        self.keeper.write_rest();
    }
}

/// The limits of each of the `sessions` of a script tried on the demo: `own`, the memory of one shared by all of them.
fn shared(own: &Limits, sessions: NonZeroUsize) -> Limits {
    let sessions = u64::try_from(sessions.get()).unwrap_or(u64::MAX);
    Limits { memory_max: Count::new(own.memory_max.get() / sessions), ..*own }
}

/// The limits of the stage's session: nothing of it reaches a disk.
fn of_stage(own: &Limits) -> Limits {
    Limits {
        spill_bytes: None,
        spill_idle: None,
        memory_max: Count::new(STAGE_DATA_MAX),
        memory_full: MemoryFull::Stop,
        memory_warn: Secs::new(0),
        added_max: Count::new(STAGE_DATA_MAX),
        untitled_keep: own.untitled_keep,
    }
}

impl Commands {
    /// The open demos that came with their tour as scripts, which `session.reset_demo` resets (SCR-13).
    pub fn tour_demos(&self) -> Vec<SessionId> {
        let sessions = self.process.sessions();
        let has_tour = |session: &&Arc<Session>| sw_demo_commands::tour_of(&***session).is_some();
        sessions.iter().filter(has_tour).map(|session| session.id).collect()
    }

    /// Keeps the start page of this PC in `keeper` (SCR-13).
    pub fn use_start_keeper(&self, keeper: Arc<dyn StartKeeper>) {
        self.process.start_desk.use_keeper(keeper);
    }

    /// The start page that was last asked to be tried out.
    #[must_use]
    pub fn start_tried(&self) -> Option<Tried> {
        self.process.start_desk.tried()
    }

    /// Plays the script `text` as a start page until the answer drops; `wake` is called when its [StartStage::state] changed.
    pub fn play_start_page(&self, text: String, wake: impl Fn() + Send + Sync + 'static) -> StartStage {
        StartStage::play(&self.process, text, wake)
    }
}
