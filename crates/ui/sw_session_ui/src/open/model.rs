//! The commands the opening sends: a dialog if asked, then `session.open_file`, on the app's own connection as the
//! person at the window.

use super::Picker;
use std::path::PathBuf;
use std::sync::Arc;
use sw_api::sw_api_types::SessionTime;
use sw_api::sw_session_api::{FileOpened, FilePathOwned, PROJECT_PATH_MAX, Spill};
use sw_panels::Api;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

/// Where the path of an open comes from.
pub(crate) enum Pick {
    /// The person picks it in a dialog.
    Ask(Arc<dyn Picker>),
    /// It is known: a file dropped.
    Path(PathBuf),
}

/// How an open ended.
#[derive(Debug)]
pub(crate) enum Done {
    /// The person closed the dialog without a pick.
    Cancelled,
    /// The file was opened, or why not.
    Opened {
        /// The file.
        file: PathBuf,
        /// What opened, or why it did not.
        result: Result<FileOpened, String>,
    },
}

/// Gets the path, then opens it from `at`.
pub(crate) async fn open(api: Api, pick: Pick, at: Option<SessionTime>) -> Done {
    let file = match pick {
        Pick::Path(file) => file,
        Pick::Ask(picker) => match picker.pick().await {
            Some(file) => file,
            None => return Done::Cancelled,
        },
    };
    let result = send(&api, &file, at).await;
    Done::Opened { file, result }
}

/// `session.open_file` of `file`.
async fn send(api: &Api, file: &std::path::Path, at: Option<SessionTime>) -> Result<FileOpened, String> {
    let text = file.to_str().ok_or_else(|| "its path is not text".to_owned())?;
    let path =
        MaxLen::<String, PROJECT_PATH_MAX>::new(text.to_owned()).map_err(|e| format!("a path is at most {PROJECT_PATH_MAX} bytes: {e}"))?;
    api.session()
        .open_file(&CallContext::local(), FilePathOwned(path), at, Spill::Later)
        .await
        .map_err(|e| e.to_string())
}
