//! What the session's keeping shows, read through the command API, and the commands it sends: every one through the
//! gate on the window's connection, as the person at it.

use std::future::Future;
use sw_api::sw_api_types::SessionId;
use sw_api::sw_session_api::{
    ChangeKind, JobInfoOwned, JobStateOwned, KeptOwned, PROJECT_PATH_MAX, ProjectPathOwned, SessionInfoOwned, SpillNote, StorageOwned,
};
use sw_panels::Api;
use ww_api::prelude::MaxLen;

/// One read of the caller's session and a free path to save it under.
#[derive(Debug, Clone)]
pub(crate) struct Shown {
    /// The session: its name, its path, whether it has unsaved changes, where its data lies.
    pub(crate) info: SessionInfoOwned,
    /// Where its data lies and how much there is.
    pub(crate) storage: StorageOwned,
    /// A free path in the projects folder, or why there is none (no disk, as on the web).
    pub(crate) suggested: Result<String, String>,
    /// The job of a save of the session that runs, by anyone.
    pub(crate) saving: Option<JobInfoOwned>,
}

impl Shown {
    /// The session was opened from or saved to a file.
    pub(crate) fn named(&self) -> bool {
        self.info.path.is_some()
    }

    /// The untitled folder its data lies in, and when and why it moved there.
    pub(crate) fn spilled(&self) -> Option<(&str, Option<&SpillNote>)> {
        match &self.storage.kept {
            KeptOwned::Spilled { path, spill } => Some((path.0.as_str(), spill.as_ref())),
            KeptOwned::Memory | KeptOwned::Saved | KeptOwned::Unknown(_) => None,
        }
    }
}

/// Whether `what` changed something the keeping shows: where the data lies, how much there is, whether it is saved.
pub(crate) fn shows(what: &ChangeKind) -> bool {
    matches!(
        what,
        ChangeKind::Storage | ChangeKind::Tapes | ChangeKind::Capture | ChangeKind::Items { .. } | ChangeKind::Entry(_) | ChangeKind::Jobs
    )
}

/// A command of the session area the keeping sends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Command {
    /// Save where the session was opened or last saved.
    Save,
    /// Save to a new file at this path and go on there.
    SaveAs(String),
    /// Close the session; with `discard`, drop its unsaved changes.
    Close {
        /// Drop the unsaved changes.
        discard: bool,
    },
    /// Bind the caller to the session of a tab to close.
    Attach(SessionId),
    /// Move the session's data from RAM to the untitled folder.
    Spill,
}

impl Command {
    /// Whether the command saves the session.
    pub(crate) fn saves(&self) -> bool {
        matches!(self, Self::Save | Self::SaveAs(_))
    }

    /// The command in words, for a notice: "Save as bench.wwt".
    pub(crate) fn what(&self) -> String {
        match self {
            Self::Save => "Save".to_owned(),
            Self::SaveAs(path) => format!("Save as {path}"),
            Self::Close { discard: false } => "Close".to_owned(),
            Self::Close { discard: true } => "Discard and close".to_owned(),
            Self::Attach(id) => format!("Focusing session {id} to close it"),
            Self::Spill => "Spill to disk".to_owned(),
        }
    }
}

/// What a finished call gives the keeping.
#[derive(Debug)]
pub(crate) enum Done {
    /// A read of the session, or why it failed.
    Read(Result<Shown, String>),
    /// A command ended, or why it failed.
    Sent {
        /// The command.
        command: Command,
        /// Why it failed.
        result: Result<(), String>,
    },
}

/// Whether `job` is a save of the session that runs.
fn saves(job: &JobInfoOwned) -> bool {
    let path = job.path.as_str();
    (path == super::SAVE || path == super::SAVE_AS) && job.state == JobStateOwned::Running
}

/// Reads the caller's session, a free path to save it under and the save that runs.
pub(crate) fn read(api: Api) -> impl Future<Output = Done> + Send + 'static {
    async move {
        let cx = api.cx();
        let shown = async {
            let info = api.session().current(&cx).await.map_err(|e| e.to_string())?;
            let storage = api.session().project().storage(&cx).await.map_err(|e| e.to_string())?;
            let suggested = api
                .session()
                .project()
                .suggest_path(&cx)
                .await
                .map(|path| path.0.into_inner())
                .map_err(|e| e.to_string());
            let jobs = api.session().jobs().list(&cx).await.map_err(|e| e.to_string())?.into_inner();
            let saving = jobs.into_iter().find(saves);
            Ok(Shown { info, storage, suggested, saving })
        };
        Done::Read(shown.await)
    }
}

/// Sends `command`.
pub(crate) fn send(api: Api, command: Command) -> impl Future<Output = Done> + Send + 'static {
    async move {
        let cx = api.cx();
        let area = api.session();
        let result = match &command {
            Command::Save => area.project().save(&cx).await.map_err(|e| e.to_string()),
            Command::SaveAs(path) => match MaxLen::<String, PROJECT_PATH_MAX>::new(path.clone()) {
                Ok(path) => area.project().save_as(&cx, ProjectPathOwned(path)).await.map_err(|e| e.to_string()),
                Err(error) => Err(format!("a path is at most {PROJECT_PATH_MAX} bytes: {error}")),
            },
            Command::Close { discard: false } => area.project().close(&cx).await.map_err(|e| e.to_string()),
            Command::Close { discard: true } => area.project().discard_and_close(&cx).await.map_err(|e| e.to_string()),
            Command::Attach(id) => area.attach(&cx, *id).await.map_err(|e| e.to_string()),
            Command::Spill => area.project().spill(&cx).await.map_err(|e| e.to_string()),
        };
        Done::Sent { command, result }
    }
}
