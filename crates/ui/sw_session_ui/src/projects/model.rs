//! What the project commands of the File menu read and send through the command API: every one through the gate on
//! the window's connection, as the person at the window.

use crate::open::Picker;
use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use sw_api::Caller;
use sw_api::sw_session_api::{PROJECT_PATH_MAX, ProjectPathOwned, RecentProjectOwned};
use sw_panels::Failed;
use ww_api::prelude::MaxLen;

/// What a finished call gives the project commands.
#[derive(Debug)]
pub(crate) enum Done {
    /// A read of the recent projects.
    Read(Vec<RecentProjectOwned>),
    /// Save as: the file saved to, `None` when the person closed the dialog, or why it failed.
    Saved(Result<Option<PathBuf>, String>),
    /// A recent project was opened, or why not.
    Opened {
        /// Its path.
        path: String,
        /// Why it was not opened.
        result: Result<(), String>,
    },
    /// The projects folder was shown, or why not.
    Shown(Result<(), String>),
}

/// A project path at most [PROJECT_PATH_MAX] bytes, for `path`.
fn path_of(path: &str) -> Result<ProjectPathOwned, String> {
    MaxLen::new(path.to_owned())
        .map(ProjectPathOwned)
        .map_err(|error| format!("a path is at most {PROJECT_PATH_MAX} bytes: {error}"))
}

/// Reads the recent projects.
pub(crate) fn read(api: Caller) -> impl Future<Output = Result<Done, Failed>> + Send + 'static {
    async move {
        let cx = api.cx();
        Ok(Done::Read(api.session().recent(&cx).await?.into_inner()))
    }
}

/// Asks for a path in a save dialog that suggests the session's free name in the projects folder, then saves the
/// session there and goes on in it.
pub(crate) fn save_as(api: Caller, picker: Arc<dyn Picker>) -> impl Future<Output = Result<Done, Failed>> + Send + 'static {
    async move {
        let cx = api.cx();
        let suggested = match api.session().project().suggest_path(&cx).await {
            Ok(path) => PathBuf::from(path.0.into_inner()),
            Err(error) => return Ok(Done::Saved(Err(error.to_string()))),
        };
        let Some(file) = picker.save(suggested).await else {
            return Ok(Done::Saved(Ok(None)));
        };
        let saved = async {
            let text = file.to_str().ok_or_else(|| "its path is not text".to_owned())?;
            let path = path_of(text)?;
            api.session().project().save_as(&cx, path).await.map_err(|e| e.to_string())
        };
        Ok(Done::Saved(saved.await.map(|()| Some(file))))
    }
}

/// Opens the project at `path` in a session of its own.
pub(crate) fn open(api: Caller, path: String) -> impl Future<Output = Result<Done, Failed>> + Send + 'static {
    async move {
        let cx = api.cx();
        let result = match path_of(&path) {
            Ok(project) => api.session().open(&cx, project).await.map(drop).map_err(|e| e.to_string()),
            Err(error) => Err(error),
        };
        Ok(Done::Opened { path, result })
    }
}

/// Shows the projects folder in the system's file manager.
pub(crate) fn show_folder(api: Caller) -> impl Future<Output = Result<Done, Failed>> + Send + 'static {
    async move {
        let cx = api.cx();
        Ok(Done::Shown(api.session().open_projects_folder(&cx).await.map_err(|e| e.to_string())))
    }
}
