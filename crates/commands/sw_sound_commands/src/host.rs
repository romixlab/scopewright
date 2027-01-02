//! What the commands on sound files need of the app that serves them.

use crate::reading::Readers;
#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
#[cfg(not(target_arch = "wasm32"))]
use sw_actors::Actors;
#[cfg(not(target_arch = "wasm32"))]
use sw_api_types::SessionId;
use sw_calls::Who;
use sw_jobs::Host;
#[cfg(not(target_arch = "wasm32"))]
use sw_paths::Folders;
use sw_session::{Editor, ItemError, Tapes};
use sw_session_api::{SessionError, SpillWhy};
use sw_session_host::{Clock, Tasks};
use sw_settings::{Bytes, SessionSettings};
#[cfg(not(target_arch = "wasm32"))]
use wire_weaver::CallContext;
#[cfg(not(target_arch = "wasm32"))]
use wire_weaver::call::Error;
use wire_weaver::call::{BoxFuture, CallError};

/// Whether more bytes fit a session's store.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Room {
    /// They fit: in RAM below its limit, or on disk; in a store that drops, they fit its limit alone.
    Fits,
    /// They fit only once the session spills to disk.
    Spill,
    /// They do not fit its RAM limit, this many bytes, and it has no disk.
    Full(Bytes),
}

/// A session that takes sound files in.
pub trait SoundSession: Host {
    /// Its clock.
    fn clock(&self) -> &Arc<dyn Clock>;

    /// Where its work runs.
    fn tasks(&self) -> &Arc<dyn Tasks>;

    /// The caller of `cx`, whose edits may come after it left.
    ///
    /// # Errors
    ///
    /// When the session does not know the caller.
    #[cfg(not(target_arch = "wasm32"))]
    fn who(&self, cx: &CallContext) -> Result<Who, Error>;

    /// Runs `edit` as `who`. The entry it makes is not noted yet.
    ///
    /// # Errors
    ///
    /// What `edit` was refused for.
    fn edit_as<T>(&self, who: &Who, edit: impl FnOnce(&mut Tapes, Editor<'_>) -> Result<T, ItemError>) -> Result<T, ItemError>;

    /// Whether `bytes` more fit its store.
    fn room_for(&self, bytes: Bytes) -> Room;

    /// Whether it can spill to disk now: its store lies in memory alone, and it has a disk.
    fn can_spill(&self) -> bool;

    /// Moves its store to disk because of `why`; done at once where it lies there.
    ///
    /// # Errors
    ///
    /// When it has no disk, or the file cannot be written.
    fn spill(self: &Arc<Self>, why: SpillWhy) -> BoxFuture<'_, Result<(), CallError<SessionError>>>;

    /// The bytes free on the disk it writes to; `None` where it writes to none that says so.
    #[cfg(not(target_arch = "wasm32"))]
    fn free(&self) -> Option<Bytes>;
}

/// The items of a file that a decoder is to read.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Undecoded {
    /// The id of the decoder.
    pub decoder: &'static str,
    /// The label of the tracks it reads.
    pub label: &'static str,
    /// The file that those tracks name.
    pub file: String,
}

/// What the commands on sound files need of the app that serves them.
///
/// The gate of the app decided on a call before it comes here.
pub trait SoundHost: Send + Sync + 'static {
    /// The app's sessions.
    type Session: SoundSession;

    /// The session the caller of `cx` is on.
    ///
    /// # Errors
    ///
    /// When the caller is on none.
    #[cfg(not(target_arch = "wasm32"))]
    fn session(&self, cx: &CallContext) -> Result<Arc<Self::Session>, Error>;

    /// Who is connected, and which files they reach.
    #[cfg(not(target_arch = "wasm32"))]
    fn actors(&self) -> &Actors;

    /// From which size on a file is offered a tape of its own, or has the session go to disk.
    fn tape_settings(&self) -> &Mutex<SessionSettings>;

    /// Who reads sound files now.
    fn readers(&self) -> Readers;

    /// The app's folders; `None` where it has none.
    #[cfg(not(target_arch = "wasm32"))]
    fn sound_folders(&self) -> Option<Folders>;

    /// The file to read for the caller of `cx`, who names `path`, found as `file`. For an agent on another PC it is the
    /// one its person was shown; `None` where that is another.
    #[cfg(not(target_arch = "wasm32"))]
    fn given(&self, cx: &CallContext, path: &str, file: PathBuf) -> Option<PathBuf>;

    /// Has the decoder `decoder` read the items that the tracks `label` of `file` hold, for `who`, once it is awaited; else
    /// why not.
    #[cfg(not(target_arch = "wasm32"))]
    fn decoded(&self, session: &Arc<Self::Session>, who: &Who, of: Undecoded) -> BoxFuture<'static, Result<(), String>>;

    /// Opens the project at `path` for the caller of `cx`, as `session.open` does.
    ///
    /// # Errors
    ///
    /// Why it does not open.
    #[cfg(not(target_arch = "wasm32"))]
    fn open_project(&self, cx: &CallContext, path: &str) -> Result<SessionId, CallError<SessionError>>;
}
