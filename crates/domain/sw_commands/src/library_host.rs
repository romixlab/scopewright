//! What the library needs of the process (DEC-1, DEC-2, DEV-39, I2C-1).

use crate::process::Process;
use crate::state::Session;
#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;
use std::sync::{Arc, MutexGuard};
use sw_api_types::{DataPathOwned, DataRefOwned, SessionId};
use sw_data::files::Elsewhere;
use sw_data_api::{DataError, EntryPageOwned, EntryQueryOwned};
use sw_library::{Details, LibraryHost, LibrarySession};
use sw_scripts::Scripting;
use sw_session::Tapes;
use sw_session_host::Tasks;
#[cfg(not(target_arch = "wasm32"))]
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};

impl LibrarySession for Session {
    fn id(&self) -> SessionId {
        self.id
    }

    fn tapes(&self) -> MutexGuard<'_, Tapes> {
        Self::tapes(self)
    }

    fn tasks(&self) -> &Arc<dyn Tasks> {
        &self.tasks
    }

    fn decoder_details(&self) -> &Details {
        &self.decoders
    }
}

impl LibraryHost for Process {
    type Session = Session;

    fn session_of(&self, cx: &CallContext) -> Result<Arc<Session>, Error> {
        Self::session(self, cx)
    }

    fn scripting(&self) -> &Scripting {
        &self.scripts
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn i2c_lists(&self) -> Option<PathBuf> {
        let files = locked(&self.files).clone()?;
        Some(files.folders().i2c_lists())
    }

    async fn entries_elsewhere(
        &self,
        cx: &CallContext,
        query: EntryQueryOwned,
        after: Option<DataPathOwned>,
    ) -> Result<EntryPageOwned, CallError<DataError>> {
        sw_data_commands::places::list(self, cx, query, after).await
    }

    fn elsewhere(&self, at: &DataRefOwned) -> Result<Elsewhere, DataError> {
        sw_data_commands::places::elsewhere(self, at)
    }
}
