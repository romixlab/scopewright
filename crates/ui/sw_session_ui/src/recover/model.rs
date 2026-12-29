//! What the recovery bar shows, read through the command API, and the commands it sends: every one through the
//! gate on the window's connection, as the person at the window.

use crate::notice::What;
use std::future::Future;
use sw_api::Caller;
use sw_api::sw_session_api::{PROJECT_PATH_MAX, ProjectPathOwned, UntitledInfoOwned};
use sw_panels::Failed;
use ww_api::prelude::MaxLen;

/// A command of the session area the recovery bar sends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Command {
    /// Opens the project at this path.
    Open(String),
    /// Discards the project at this path, unopened.
    Discard(String),
}

/// What a finished call gives the recovery bar.
#[derive(Debug)]
pub(crate) enum Done {
    /// A read of the spilled untitled projects left to recover.
    Read(Vec<UntitledInfoOwned>),
    /// A command ended, or why it failed.
    Sent {
        /// The command.
        command: Command,
        /// Why it failed.
        result: Result<(), String>,
    },
}

/// Reads the spilled untitled projects left to recover.
pub(crate) fn read(api: Caller) -> impl Future<Output = Result<Done, Failed>> + Send + 'static {
    async move {
        let cx = api.cx();
        let list = api.session().untitled(&cx).await?.into_inner();
        Ok(Done::Read(list))
    }
}

/// A project path at most [PROJECT_PATH_MAX] bytes, for `path`.
pub(super) fn path_of(path: &str) -> Result<ProjectPathOwned, String> {
    MaxLen::new(path.to_owned())
        .map(ProjectPathOwned)
        .map_err(|error| format!("a path is at most {PROJECT_PATH_MAX} bytes: {error}"))
}

/// Sends `command`.
pub(crate) fn send(api: Caller, command: Command) -> impl Future<Output = Result<Done, Failed>> + Send + 'static {
    async move {
        let cx = api.cx();
        let area = api.session();
        let result = match &command {
            Command::Open(path) => match path_of(path) {
                Ok(path) => area.open(&cx, path).await.map(drop).map_err(|e| e.to_string()),
                Err(error) => Err(error),
            },
            Command::Discard(path) => match path_of(path) {
                Ok(path) => area.discard_untitled(&cx, path).await.map_err(|e| e.to_string()),
                Err(error) => Err(error),
            },
        };
        Ok(Done::Sent { command, result })
    }
}

impl What for Command {
    fn what(&self) -> String {
        match self {
            Self::Open(path) => format!("Open {path}"),
            Self::Discard(path) => format!("Discard {path}"),
        }
    }
}
