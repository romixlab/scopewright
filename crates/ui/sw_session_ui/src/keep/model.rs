//! What the session's keeping shows, read through the command API, and the commands it sends: every one through the
//! gate on the window's connection, as the person at it.

use crate::notice::What;
use crate::open::{NO_DIALOG, Picker};
use crate::saves::session_of;
use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use sw_api::Caller;
use sw_api::sw_api_types::SessionId;
use sw_api::sw_session_api::{
    ChangeKind, JobInfoOwned, JobStateOwned, KeptOwned, PROJECT_PATH_MAX, ProjectPathOwned, SessionError, SessionInfoOwned, SpillNote,
    StorageOwned,
};
use sw_panels::Failed;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::Count;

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
    /// Ask for the file in the save dialog, which suggests this name, and save there.
    AskSaveAs(String),
    /// Close the session; with `discard`, drop its unsaved changes.
    Close {
        /// Drop the unsaved changes.
        discard: bool,
    },
    /// Bind the caller to the session of a tab to close.
    Attach(SessionId),
    /// Move the session's data from RAM to the untitled folder.
    Spill,
    /// Lose what ended recordings hold in RAM only and the disk refuses, at most this many bytes.
    GiveUp(u64),
}

/// Why a command failed.
#[derive(Debug)]
pub(crate) struct Refusal {
    /// What the person reads.
    pub(crate) text: String,
    /// Data of the session waits for room on the disk (REC-27): the close ask says more.
    pub(crate) is_full: bool,
    /// The session as it is now, where a close was refused over changes made since it was read or saved: they are asked about.
    pub(crate) unsaved: Option<Box<Shown>>,
}

impl From<String> for Refusal {
    fn from(text: String) -> Self {
        Self { text, is_full: false, unsaved: None }
    }
}

impl From<CallError<SessionError>> for Refusal {
    fn from(error: CallError<SessionError>) -> Self {
        let is_full = matches!(error, CallError::Api(SessionError::DiskFull { .. }));
        Self { text: error.to_string(), is_full, unsaved: None }
    }
}

impl Command {
    /// Whether the command saves the session.
    pub(crate) fn saves(&self) -> bool {
        matches!(self, Self::Save | Self::SaveAs(_) | Self::AskSaveAs(_))
    }
}

/// What a finished call gives the keeping.
#[derive(Debug)]
pub(crate) enum Done {
    /// A read of the session.
    Read(Shown),
    /// The person closed the save dialog of the close ask without a pick.
    Dismissed,
    /// A command ended, or why it failed.
    Sent {
        /// The command.
        command: Command,
        /// The session a save is of.
        of: Option<SessionId>,
        /// Why it failed.
        result: Result<(), Refusal>,
    },
}

/// Whether `job` is a save of the session that runs.
fn saves(job: &JobInfoOwned) -> bool {
    let path = job.path.as_str();
    (path == super::SAVE || path == super::SAVE_AS) && job.state == JobStateOwned::Running
}

/// Reads the caller's session, a free path to save it under and the save that runs.
pub(crate) fn read(api: Caller) -> impl Future<Output = Result<Done, Failed>> + Send + 'static {
    async move { look(&api).await.map(Done::Read) }
}

/// The caller's session as it is now.
async fn look(api: &Caller) -> Result<Shown, Failed> {
    let cx = api.cx();
    let info = api.session().current(&cx).await?;
    let storage = api.session().project().storage(&cx).await?;
    let suggested = api
        .session()
        .project()
        .suggest_path(&cx)
        .await
        .map(|path| path.0.into_inner())
        .map_err(|e| e.to_string());
    let jobs = api.session().jobs().list(&cx).await?.into_inner();
    let saving = jobs.into_iter().find(saves);
    Ok(Shown { info, storage, suggested, saving })
}

/// The caller's session, if it has changes to ask about: not while a save runs, which a close waits for.
async fn unsaved_now(api: &Caller) -> Option<Box<Shown>> {
    let shown = look(api).await.ok()?;
    (shown.info.unsaved && shown.saving.is_none()).then(|| Box::new(shown))
}

/// Saves the session to `path` and goes on there.
async fn save_as(api: &Caller, path: String) -> Result<(), Refusal> {
    let path =
        MaxLen::<String, PROJECT_PATH_MAX>::new(path).map_err(|error| format!("a path is at most {PROJECT_PATH_MAX} bytes: {error}"))?;
    api.session().project().save_as(&api.cx(), ProjectPathOwned(path)).await.map_err(Refusal::from)
}

/// The file the save dialog of `picker` answers; `None` when the person closed it.
async fn asked(picker: Option<Arc<dyn Picker>>, suggested: &str) -> Result<Option<String>, String> {
    let picker = picker.ok_or_else(|| NO_DIALOG.to_owned())?;
    let Some(file) = picker.save(PathBuf::from(suggested)).await? else {
        return Ok(None);
    };
    file.to_str().map(|text| Some(text.to_owned())).ok_or_else(|| "its path is not text".to_owned())
}

/// Sends `command`, asking for a file through `picker` where it needs one.
pub(crate) fn send(
    api: Caller,
    command: Command,
    picker: Option<Arc<dyn Picker>>,
) -> impl Future<Output = Result<Done, Failed>> + Send + 'static {
    async move {
        let of = if command.saves() { session_of(&api).await } else { None };
        let path = match &command {
            Command::AskSaveAs(suggested) => match asked(picker, suggested).await {
                Ok(None) => return Ok(Done::Dismissed),
                path => path,
            },
            Command::SaveAs(path) => Ok(Some(path.clone())),
            _ => Ok(None),
        };
        let result = match path {
            Ok(Some(path)) => save_as(&api, path).await,
            Ok(None) => done(&api, &command).await,
            Err(error) => Err(error.into()),
        };
        let result = match result {
            Err(why) if command == (Command::Close { discard: false }) && !why.is_full => {
                Err(Refusal { unsaved: unsaved_now(&api).await, ..why })
            }
            result => result,
        };
        Ok(Done::Sent { command, of, result })
    }
}

/// Has the session do `command`, which needs no path.
async fn done(api: &Caller, command: &Command) -> Result<(), Refusal> {
    let (cx, area) = (api.cx(), api.session());
    let done = match command {
        Command::Save => area.project().save(&cx).await,
        // they came with their path, or nobody chose one
        Command::SaveAs(_) | Command::AskSaveAs(_) => Ok(()),
        Command::Close { discard: false } => area.project().close(&cx).await,
        Command::Close { discard: true } => area.project().discard_and_close(&cx).await,
        Command::Attach(id) => area.attach(&cx, *id).await,
        Command::Spill => area.project().spill(&cx).await,
        Command::GiveUp(seen) => area.project().give_up_unwritten(&cx, Count::new(*seen)).await.map(drop),
    };
    done.map_err(Refusal::from)
}

impl What for Command {
    fn what(&self) -> String {
        match self {
            Self::Save => "Save".to_owned(),
            Self::SaveAs(path) => format!("Save as {path}"),
            Self::AskSaveAs(_) => "Save as".to_owned(),
            Self::Close { discard: false } => "Close".to_owned(),
            Self::Close { discard: true } => "Discard and close".to_owned(),
            Self::Attach(id) => format!("Focusing {id} to close it"),
            Self::Spill => "Spill to disk".to_owned(),
            Self::GiveUp(_) => "Losing the data the disk refuses".to_owned(),
        }
    }
}
