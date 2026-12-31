//! What `session.exports` needs of the process (FILE-15).

use crate::process::Process;
use crate::state::Session;
use crate::{project, sending};
#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;
use std::sync::{Arc, MutexGuard};
use sw_actors::Actors;
use sw_api_types::TrackRef;
use sw_data_api::DataError;
use sw_describe::Describers;
use sw_export_programs::{Export, ExportHost, ExportModules, ExportedSession};
use sw_exports_api::{EXPORT_SETTINGS_MAX, ExportRefused};
use sw_jobs::Jobs;
#[cfg(not(target_arch = "wasm32"))]
use sw_paths::Folders;
use sw_session::Tapes;
#[cfg(not(target_arch = "wasm32"))]
use sw_session_api::SessionError;
use sw_session_api::{ChangeKind, SessionInfoOwned};
use sw_session_host::Tasks;
use sw_session_host::lock::locked;
use sw_settings::ExportsSettings;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;

impl ExportedSession for Session {
    fn info(&self) -> SessionInfoOwned {
        Self::info(self)
    }

    fn tapes(&self) -> MutexGuard<'_, Tapes> {
        Self::tapes(self)
    }

    fn jobs(&self) -> MutexGuard<'_, Jobs> {
        self.work.jobs()
    }

    fn tasks(&self) -> &Arc<dyn Tasks> {
        &self.tasks
    }

    fn describers(&self) -> &Arc<Describers> {
        &self.describers
    }

    fn note(&self, what: ChangeKind) {
        Self::note(self, what);
    }
}

impl ExportHost for Process {
    type Session = Session;

    const PROJECT_EXTENSION: &'static str = project::EXTENSION;

    fn export_modules(&self) -> &Arc<ExportModules> {
        &self.export_modules
    }

    fn export_settings(&self) -> ExportsSettings {
        locked(&self.exports).clone()
    }

    fn app_version(&self) -> String {
        locked(&self.app_version).clone()
    }

    fn actors(&self) -> &Arc<Actors> {
        &self.actors
    }

    fn tasks(&self) -> &Arc<dyn Tasks> {
        &self.tasks
    }

    fn session_of(&self, cx: &CallContext) -> Result<Arc<Session>, Error> {
        Self::session(self, cx)
    }

    fn note(&self, what: ChangeKind) {
        Self::note(self, what);
    }

    fn exports_of(&self, session: &Session) -> Result<MaxLen<String, EXPORT_SETTINGS_MAX>, ExportRefused> {
        sw_data_commands::settings::exports_of(self, session)
    }

    async fn keep_exports(&self, cx: &CallContext, groups: &str) -> Result<(), CallError<DataError>> {
        sw_data_commands::settings::keep_exports(self, cx, groups).await
    }

    fn let_run(&self, cx: &CallContext, export: &Export<'_>) -> Result<(), Error> {
        sending::let_run(self, cx, export)
    }

    fn let_read(&self, cx: &CallContext, session: &Session, tracks: &[TrackRef]) -> Result<(), Error> {
        crate::camera::let_read(self, cx, (session, tracks))
    }

    fn no_files() -> Error {
        Error::unavailable(project::NO_FILES)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn folders(&self) -> Option<Folders> {
        locked(&self.folders).clone()
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn file_to_write(
        &self,
        folders: &Folders,
        cx: &CallContext,
        (path, extension, arg): (&str, &str, u8),
    ) -> Result<PathBuf, CallError<SessionError>> {
        let named = project::Named { path, extension, arg };
        project::file_named(folders, &self.actors, (cx, sw_actors::Access::Write), named)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn not_begun(error: &std::io::Error) -> CallError<SessionError> {
        project::io("exported", error)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn log_failed(why: &str) {
        crate::marks::export_failed(why);
    }
}
