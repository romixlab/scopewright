//! What the commands on sound files need of the process and its sessions (FILE-2).

use crate::process::Process;
use crate::state::Session;
#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
#[cfg(not(target_arch = "wasm32"))]
use sw_actors::Actors;
use sw_calls::Who;
#[cfg(not(target_arch = "wasm32"))]
use sw_paths::Folders;
use sw_session::{Editor, ItemError, Tapes};
#[cfg(not(target_arch = "wasm32"))]
use sw_api_types::SessionId;
use sw_session_api::{SessionError, SpillWhy};
#[cfg(not(target_arch = "wasm32"))]
use sw_session_host::lock::locked;
use sw_session_host::{Clock, Tasks};
use sw_settings::{Bytes, SessionSettings};
use sw_sound_commands::{Readers, Room, SoundHost, SoundSession};
#[cfg(not(target_arch = "wasm32"))]
use wire_weaver::CallContext;
#[cfg(not(target_arch = "wasm32"))]
use wire_weaver::call::Error;
use wire_weaver::call::{BoxFuture, CallError};

impl SoundSession for Session {
    fn clock(&self) -> &Arc<dyn Clock> {
        &self.clock
    }

    fn tasks(&self) -> &Arc<dyn Tasks> {
        &self.tasks
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn who(&self, cx: &CallContext) -> Result<Who, Error> {
        Self::who(self, cx)
    }

    fn edit_as<T>(&self, who: &Who, edit: impl FnOnce(&mut Tapes, Editor<'_>) -> Result<T, ItemError>) -> Result<T, ItemError> {
        Self::edit_as(self, who, edit)
    }

    fn room_for(&self, bytes: Bytes) -> Room {
        crate::memory::room_for(self, bytes)
    }

    fn can_spill(&self) -> bool {
        crate::memory::can_spill(self)
    }

    fn spill(self: &Arc<Self>, why: SpillWhy) -> BoxFuture<'_, Result<(), CallError<SessionError>>> {
        Box::pin(async move { crate::memory::spill(self, why).await.map(|_| ()) })
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn free(&self) -> Option<Bytes> {
        crate::disk::free(self)
    }
}

impl SoundHost for Process {
    type Session = Session;

    #[cfg(not(target_arch = "wasm32"))]
    fn session(&self, cx: &CallContext) -> Result<Arc<Session>, Error> {
        Self::session(self, cx)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn actors(&self) -> &Actors {
        &self.actors
    }

    fn tape_settings(&self) -> &Mutex<SessionSettings> {
        &self.tape_settings
    }

    fn readers(&self) -> Readers {
        Readers {
            importer: self.desk.importer(),
            in_use: self.modules_in_use().readers,
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn sound_folders(&self) -> Option<Folders> {
        locked(&self.files).as_ref().map(|files| files.folders().clone())
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn given(&self, cx: &CallContext, path: &str, file: PathBuf) -> Option<PathBuf> {
        crate::far_reads::given(self, cx, path, file)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn open_project(&self, cx: &CallContext, path: &str) -> Result<SessionId, CallError<SessionError>> {
        crate::opening::open(self, cx, path)
    }
}
