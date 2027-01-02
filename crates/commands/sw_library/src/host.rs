//! What the library needs of the app that serves it.

use crate::decoders::Details;
#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;
use std::sync::{Arc, MutexGuard};
use sw_api_types::{DataPathOwned, DataRefOwned, SessionId};
use sw_data::files::Elsewhere;
use sw_data_api::{DataError, EntryPageOwned, EntryQueryOwned};
use sw_scripts::Scripting;
use sw_session::Tapes;
use sw_session_host::Tasks;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};

/// A session whose project adds to the library.
pub trait LibrarySession: Send + Sync + 'static {
    /// Its number.
    fn id(&self) -> SessionId;

    /// Its tapes, held for as long as the guard lives.
    fn tapes(&self) -> MutexGuard<'_, Tapes>;

    /// Where work runs that blocks.
    fn tasks(&self) -> &Arc<dyn Tasks>;

    /// What its decoder scripts came to when they were compiled last.
    fn decoder_details(&self) -> &Details;
}

/// What the library needs of the app that serves it.
pub trait LibraryHost: Send + Sync + 'static {
    /// The app's sessions.
    type Session: LibrarySession;

    /// The session the caller of `cx` acts on.
    ///
    /// # Errors
    ///
    /// When the caller has none.
    fn session_of(&self, cx: &CallContext) -> Result<Arc<Self::Session>, Error>;

    /// The scripts of the app's sessions, and what runs them.
    fn scripting(&self) -> &Scripting;

    /// The folder of the saved I2C lists; `None` for an app without folders.
    #[cfg(not(target_arch = "wasm32"))]
    fn i2c_lists(&self) -> Option<PathBuf>;

    /// One page of the entries of a place other than the project, after the path `after`, as `data.list` answers it.
    fn entries_elsewhere(
        &self,
        cx: &CallContext,
        query: EntryQueryOwned,
        after: Option<DataPathOwned>,
    ) -> impl Future<Output = Result<EntryPageOwned, CallError<DataError>>> + Send;

    /// The entry `at` of a place other than the project. It waits for the disk.
    ///
    /// # Errors
    ///
    /// No such place, and why the entry does not read.
    fn elsewhere(&self, at: &DataRefOwned) -> Result<Elsewhere, DataError>;
}
