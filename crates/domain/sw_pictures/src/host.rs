//! What the pictures and films need of the app that serves them.

use crate::studio::Studio;
#[cfg(not(target_arch = "wasm32"))]
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use sw_actors::{Actors, Connection, ProjectKey};
use sw_agent::TileId;
use sw_api_types::SessionId;
use sw_areas::Areas;
use sw_jobs::Jobs;
#[cfg(not(target_arch = "wasm32"))]
use sw_paths::{Folders, Trash};
use sw_session::Tapes;
use sw_session_api::ChangeKind;
#[cfg(not(target_arch = "wasm32"))]
use sw_session_api::SessionError;
use sw_session_host::{Clock, Tasks};
use wire_weaver::CallContext;
#[cfg(not(target_arch = "wasm32"))]
use wire_weaver::call::CallError;
use wire_weaver::call::Error;

/// A session whose lanes are drawn, filmed and heard.
pub trait PicturedSession: Send + Sync + 'static {
    /// Its number.
    fn id(&self) -> SessionId;

    /// Its tapes, held for as long as the guard lives.
    fn tapes(&self) -> MutexGuard<'_, Tapes>;

    /// Its jobs, held for as long as the guard lives.
    fn jobs(&self) -> MutexGuard<'_, Jobs>;

    /// How many times its tapes moved to another store.
    fn stores(&self) -> u64;

    /// Whether it closes.
    fn is_closing(&self) -> bool;

    /// Notes that `what` changed, for the callers that follow the session's changes.
    fn note(&self, what: ChangeKind);

    /// Wakes those that follow the session's changes, though none is noted.
    fn wake(&self);
}

/// What the pictures and films need of the app that serves them.
pub trait PictureHost: Send + Sync + 'static {
    /// The app's sessions.
    type Session: PicturedSession;

    /// What the app takes pictures and makes films with.
    fn studio(&self) -> &Studio;

    /// The areas the person drew.
    fn areas(&self) -> &Mutex<Areas>;

    /// Who calls, and what each may do.
    fn actors(&self) -> &Arc<Actors>;

    /// The clock a caller waits on.
    fn clock(&self) -> &Arc<dyn Clock>;

    /// Where work runs that blocks.
    fn tasks(&self) -> &Arc<dyn Tasks>;

    /// The open sessions, oldest first.
    fn sessions(&self) -> Vec<Arc<Self::Session>>;

    /// The session the caller of `cx` acts on.
    ///
    /// # Errors
    ///
    /// When the caller has none.
    fn session_of(&self, cx: &CallContext) -> Result<Arc<Self::Session>, Error>;

    /// The project the call of `cx` is for, and its session.
    ///
    /// # Errors
    ///
    /// When the caller has none, or it closed.
    fn fixed_of(&self, cx: &CallContext) -> Result<(ProjectKey, Arc<Self::Session>), Error>;

    /// Whether the project `key` is open.
    fn is_open(&self, key: ProjectKey) -> bool;

    /// The tile the caller on `connection` runs in; `None` for one outside the app.
    fn tile_of(&self, connection: Connection) -> Option<TileId>;

    /// Whether the person let the agent or script on `connection` see the frames of the cameras of `project` (CAM-3).
    fn sees_frames(&self, connection: Connection, project: ProjectKey) -> bool;

    /// The app's folders; `None` for an app without files.
    #[cfg(not(target_arch = "wasm32"))]
    fn folders(&self) -> Option<Folders>;

    /// The file that `named.0`, argument `named.2` of the call of `cx`, names in `folders` for the caller to write, with
    /// the extension `named.1`.
    ///
    /// # Errors
    ///
    /// When the caller may write no such file.
    #[cfg(not(target_arch = "wasm32"))]
    fn file_to_write(&self, folders: &Folders, cx: &CallContext, named: (&str, &str, u8)) -> Result<PathBuf, CallError<SessionError>>;

    /// Puts `file` in `trash`.
    ///
    /// # Errors
    ///
    /// When the trash does not take it.
    #[cfg(not(target_arch = "wasm32"))]
    fn to_trash(trash: &Trash, file: &Path) -> Result<(), Box<dyn core::error::Error>>;
}
