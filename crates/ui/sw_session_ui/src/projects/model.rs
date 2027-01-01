//! What the project commands of the File menu read and send through the command API: every one through the gate on
//! the window's connection, as the person at the window.

use crate::open::Picker;
use crate::saves::session_of;
use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use sw_api::Caller;
use sw_api::sw_api_types::SessionId;
use sw_api::sw_session_api::{PROJECT_PATH_MAX, ProjectPathOwned, RecentProjectOwned};
use sw_panels::Failed;
use ww_api::prelude::MaxLen;

/// What a finished call gives the project commands.
#[derive(Debug)]
pub(crate) enum Done {
    /// A read of the recent projects.
    Read(Vec<RecentProjectOwned>),
    /// Save as ended.
    Saved {
        /// The session it is of.
        of: Option<SessionId>,
        /// The file saved to, `None` when the person closed the dialog, or why it failed.
        result: Result<Option<PathBuf>, String>,
    },
    /// The file name a download of the session is suggested.
    Suggested(String),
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
        let of = session_of(&api).await;
        Ok(Done::Saved { of, result: asked(&api, &*picker).await })
    }
}

/// Saves the session to the file `picker` answers, and gives it; `None` when the person closed the dialog.
async fn asked(api: &Caller, picker: &dyn Picker) -> Result<Option<PathBuf>, String> {
    let suggested = api.session().project().suggest_path(&api.cx()).await.map_err(|e| e.to_string())?;
    let Some(file) = picker.save(PathBuf::from(suggested.0.into_inner())).await? else {
        return Ok(None);
    };
    saved_to(api, file.to_str().ok_or("its path is not text")?).await?;
    Ok(Some(file))
}

/// Saves the session as `file` and goes on there.
async fn saved_to(api: &Caller, file: &str) -> Result<(), String> {
    let path = path_of(file)?;
    api.session().project().save_as(&api.cx(), path).await.map_err(|e| e.to_string())
}

/// The file name a download of the session is suggested.
pub(crate) fn suggest(api: Caller) -> impl Future<Output = Result<Done, Failed>> + Send + 'static {
    async move {
        let suggested = api.session().project().suggest_path(&api.cx()).await;
        Ok(match suggested {
            Ok(path) => Done::Suggested(path.0.into_inner()),
            Err(error) => Done::Saved { of: session_of(&api).await, result: Err(error.to_string()) },
        })
    }
}

/// Downloads the session as `file`, the name the person gave.
pub(crate) fn save_to(api: Caller, file: String) -> impl Future<Output = Result<Done, Failed>> + Send + 'static {
    async move {
        let of = session_of(&api).await;
        let result = saved_to(&api, &file).await.map(|()| Some(PathBuf::from(file)));
        Ok(Done::Saved { of, result })
    }
}

/// Opens the project at `path` in a session of its own.
pub(crate) fn open(api: Caller, path: String) -> impl Future<Output = Result<Done, Failed>> + Send + 'static {
    async move {
        let result = opened(&api, &path).await;
        Ok(Done::Opened { path, result })
    }
}

/// Opens the project at `path` in a session of its own; the error says why not.
pub(crate) async fn opened(api: &Caller, path: &str) -> Result<(), String> {
    api.session().open(&api.cx(), path_of(path)?).await.map(drop).map_err(|e| e.to_string())
}

/// Shows the projects folder in the system's file manager.
pub(crate) fn show_folder(api: Caller) -> impl Future<Output = Result<Done, Failed>> + Send + 'static {
    async move {
        let cx = api.cx();
        Ok(Done::Shown(api.session().open_projects_folder(&cx).await.map_err(|e| e.to_string())))
    }
}
