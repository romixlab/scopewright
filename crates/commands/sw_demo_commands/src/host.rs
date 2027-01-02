//! What the demo and the start page need of the app that serves them.

use core::any::Any;
use core::num::NonZeroUsize;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, OnceLock, Weak};
use sw_actors::{Actors, Connection};
use sw_api::Caller;
use sw_api_types::{EntryRef, SESSION_NAME_MAX, SessionId, SessionTime};
use sw_layout_commands::{LayoutHost, LayoutSession};
use sw_recording::RecordHost;
use sw_script_track::StartHost;
use sw_scripts::ScriptHost;
use sw_session::{Editor, ItemError, Tapes};
use sw_session_api::SessionError;
use sw_session_host::{ProjectSettings, Tasks};
use wire_weaver::CallContext;
use wire_weaver::by_path::ByPath;
use wire_weaver::call::CallError;
use wire_weaver::slot::MountBackend;
use ww_api::prelude::MaxLen;

/// What stays in the process for as long as a session holds it, and goes as the last one lets go of it.
pub type Stays = dyn Any + Send + Sync;

/// A session of the app `H`.
pub type SessionOf<H> = <H as RecordHost>::Session;

/// What a session command answers.
pub type Reply<T> = Result<T, CallError<SessionError>>;

/// A session that may show a demo.
pub trait DemoSession: LayoutSession {
    /// Its actors.
    fn actors(&self) -> &Arc<Actors>;

    /// Whether it shows a demo, until that project closes.
    fn is_demo(&self) -> &AtomicBool;

    /// Where the tour of its demo begins on the timeline, for a demo that came with one.
    fn tour_from(&self) -> &OnceLock<SessionTime>;

    /// The demo's pretend dongle, while it is the demo.
    fn dongle(&self) -> &Mutex<Option<Arc<Stays>>>;

    /// Runs `edit` as the caller of `cx`, and notes the entry it made.
    ///
    /// # Errors
    ///
    /// What `edit` was refused for, and a caller who is no actor.
    fn edit(&self, cx: &CallContext, edit: impl FnOnce(&mut Tapes, Editor<'_>) -> Result<EntryRef, ItemError>) -> Reply<()>;
}

/// What the demo and the start page need of the app that serves them.
pub trait DemoHost:
    LayoutHost + RecordHost<Session: DemoSession> + StartHost + ScriptHost<Session = <Self as RecordHost>::Session>
{
    /// The commands of the app as a window calls them.
    type Commands: Clone + Send + Sync + 'static;

    /// The commands as the caller on `caller` calls them.
    fn commands(self: &Arc<Self>, caller: Connection) -> Self::Commands;

    /// The commands by path as the caller on `caller` reaches them, with their model.
    fn by_path(self: &Arc<Self>, caller: Connection) -> Arc<dyn ByPath>;

    /// The caller on `caller`.
    fn caller_on(self: &Arc<Self>, caller: Connection) -> Caller;

    /// The app's settings, with a project's on top in its own session.
    fn settings(&self) -> &Arc<Mutex<ProjectSettings>>;

    /// The demo's pretend dongle, held by the demo sessions.
    fn staying(&self) -> &Mutex<Option<Weak<Stays>>>;

    /// The number of the session `caller` acts on.
    fn session_id_of(&self, caller: Connection) -> SessionId;

    /// The session the person of `cx` is about to leave; `None` for an agent or a script, which stays.
    fn leaving(&self, cx: &CallContext) -> Option<Arc<SessionOf<Self>>>;

    /// Makes a session named `name` with an untitled project for the caller of `cx`, who stays where it is.
    ///
    /// # Errors
    ///
    /// When as many are open as may be, and when its project is not made.
    fn make(&self, cx: &CallContext, name: MaxLen<String, SESSION_NAME_MAX>) -> Reply<Arc<SessionOf<Self>>>;

    /// Notes that the caller of `cx` made `session`.
    fn made_by(&self, cx: &CallContext, session: &SessionOf<Self>);

    /// Takes the session `id` out, which nobody is on.
    fn remove(&self, id: SessionId);

    /// Moves the caller of `cx` to the session `id`.
    ///
    /// # Errors
    ///
    /// When it closed meanwhile.
    fn enter(&self, cx: &CallContext, id: SessionId) -> Reply<()>;

    /// Closes the session `left` for `id`, where it is another one that holds nothing.
    fn replace_empty(&self, left: Option<Arc<SessionOf<Self>>>, id: SessionId);

    /// Where a script's output goes that is no longer kept in memory; `None` for sessions in memory.
    fn script_output(&self) -> Option<PathBuf>;

    /// Another app in memory over `actors`, on the clock and the tasks of this one: no folder, no hub, no device. The memory of
    /// one session here is shared by the sessions a script may have there, the first number; the second is its `session.open_max`.
    ///
    /// # Errors
    ///
    /// In words, when its first session is not made.
    fn apart(&self, actors: Arc<Actors>, sessions: (NonZeroUsize, NonZeroUsize)) -> Result<Arc<Self>, String>;

    /// Another app in memory over `actors` for a start page, its work run by `tasks`. Its session is named `name`, holds at most
    /// [STAGE_DATA_MAX](crate::STAGE_DATA_MAX) and has a number that no session of the person's has.
    ///
    /// # Errors
    ///
    /// In words, when its session is not made.
    fn stage(&self, actors: Arc<Actors>, tasks: Arc<dyn Tasks>, name: &str) -> Result<Arc<Self>, String>;

    /// Mounts `backend` under `role`, in place of what was there.
    ///
    /// # Errors
    ///
    /// In words, for a role that is none.
    fn mount(self: &Arc<Self>, role: &str, backend: Arc<dyn MountBackend>) -> Result<(), String>;

    /// Ends every session, as the app quits.
    fn quit(&self);
}
