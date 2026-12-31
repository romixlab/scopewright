//! What `session.exports` needs of the app that serves it.

use crate::ExportModules;
#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;
use std::sync::{Arc, MutexGuard};
use sw_actors::Actors;
use sw_api_types::TrackRef;
use sw_data_api::DataError;
use sw_describe::Describers;
use sw_exports_api::{EXPORT_SETTINGS_MAX, ExportRefused};
use sw_jobs::Jobs;
#[cfg(not(target_arch = "wasm32"))]
use sw_paths::Folders;
use sw_session::Tapes;
#[cfg(not(target_arch = "wasm32"))]
use sw_session_api::SessionError;
use sw_session_api::{ChangeKind, SessionInfoOwned};
use sw_session_host::Tasks;
use sw_settings::ExportsSettings;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;

/// A session whose data is exported.
pub trait ExportedSession: Send + Sync + 'static {
    /// What `session.list` shows of it.
    fn info(&self) -> SessionInfoOwned;

    /// Its tapes, held for as long as the guard lives.
    fn tapes(&self) -> MutexGuard<'_, Tapes>;

    /// Its jobs, held for as long as the guard lives.
    fn jobs(&self) -> MutexGuard<'_, Jobs>;

    /// Where work runs that blocks.
    fn tasks(&self) -> &Arc<dyn Tasks>;

    /// How the items of each type the app knows are told as text.
    fn describers(&self) -> &Arc<Describers>;

    /// Notes that `what` changed, for the callers that follow the session's changes.
    fn note(&self, what: ChangeKind);
}

/// An export about to run, as whoever let it run has to have judged it.
pub struct Export<'a> {
    /// The command: one of those [starts_programs](crate::starts_programs) names.
    pub path: &'a str,
    /// The format it names.
    pub format: &'a str,
    /// Its program can open connections now.
    pub sends: bool,
    /// The files it writes that agents follow as instructions.
    pub instructions: &'a [String],
}

/// What `session.exports` needs of the app that serves it.
pub trait ExportHost: Send + Sync + 'static {
    /// The app's sessions.
    type Session: ExportedSession;

    /// The extension of a project's file, which no export takes.
    const PROJECT_EXTENSION: &'static str;

    /// The modules in use.
    fn export_modules(&self) -> &Arc<ExportModules>;

    /// The program's settings of an export, below a project's own.
    fn export_settings(&self) -> ExportsSettings;

    /// The version of the app that exported files name.
    fn app_version(&self) -> String;

    /// Who calls, and what each may do.
    fn actors(&self) -> &Arc<Actors>;

    /// Where work runs that blocks.
    fn tasks(&self) -> &Arc<dyn Tasks>;

    /// The session the caller of `cx` acts on.
    ///
    /// # Errors
    ///
    /// When the caller has none.
    fn session_of(&self, cx: &CallContext) -> Result<Arc<Self::Session>, Error>;

    /// Notes that `what` of the app changed, for the callers that follow any session.
    fn note(&self, what: ChangeKind);

    /// The export settings that the project of `session` brings with it and that are in use; empty for none.
    ///
    /// # Errors
    ///
    /// When they do not read.
    fn exports_of(&self, session: &Self::Session) -> Result<MaxLen<String, EXPORT_SETTINGS_MAX>, ExportRefused>;

    /// Keeps `groups`, export settings as JSON that the modules took, as the caller's project's own; empty takes them out.
    fn keep_exports(&self, cx: &CallContext, groups: &str) -> impl Future<Output = Result<(), CallError<DataError>>> + Send;

    /// Takes what let the caller of `cx` run `export`, also where that goes no further, so that no later call finds it.
    ///
    /// # Errors
    ///
    /// It was let run as one that keeps the data here, or as one that writes none of its instruction files.
    fn let_run(&self, cx: &CallContext, export: &Export<'_>) -> Result<(), Error>;

    /// Refuses an export of `tracks` of `session` for the caller of `cx`, where one is a camera whose frames the caller may not
    /// see (CAM-3).
    ///
    /// # Errors
    ///
    /// When one is.
    fn let_read(&self, cx: &CallContext, session: &Self::Session, tracks: &[TrackRef]) -> Result<(), Error>;

    /// Why nothing is written where the app has no files.
    fn no_files() -> Error;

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

    /// The answer to an export that did not start for `error`, which the log keeps.
    #[cfg(not(target_arch = "wasm32"))]
    fn not_begun(error: &std::io::Error) -> CallError<SessionError>;

    /// Logs that an export left no file, because of `why`.
    #[cfg(not(target_arch = "wasm32"))]
    fn log_failed(why: &str);
}
