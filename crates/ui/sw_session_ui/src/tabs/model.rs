//! What the project tabs show, read through the command API, and the commands they send: every one through the gate
//! on the window's connection, as the person at it.

use crate::notice::What;
use std::future::Future;
use sw_api::Caller;
use sw_api::sw_api_types::SessionId;
use sw_api::sw_session_api::{
    AlignmentOwned, COMPARED_MAX, ChangeKind, DemoKind, PROJECT_PATH_MAX, ProjectPathOwned, SESSION_NAME_MAX, SessionInfoOwned,
};
use sw_panels::Failed;
use ww_api::prelude::MaxLen;
use ww_si::Index;
use ww_si::units::Entry;

/// The name of a session the `+` button opens.
pub(crate) const NEW_NAME: &str = "untitled";

/// One tab: a session as the strip shows it.
#[derive(Debug, Clone)]
pub(crate) struct Tab {
    /// The session.
    pub(crate) info: SessionInfoOwned,
    /// Its id as the strip names it.
    pub(crate) key: String,
}

/// One read of the open sessions and the caller's.
#[derive(Debug, Clone)]
pub(crate) struct Listed {
    /// Every open session, oldest first.
    pub(crate) tabs: Vec<Tab>,
    /// The caller's session: the focused tab.
    pub(crate) current: SessionId,
}

impl Listed {
    /// The session the strip names `key`.
    pub(crate) fn find(&self, key: &str) -> Option<&Tab> {
        self.tabs.iter().find(|tab| tab.key == key)
    }
}

/// Whether `what` changed something the tabs show: which sessions are open, their names and whether they are saved.
pub(crate) fn shows(what: &ChangeKind) -> bool {
    matches!(what, ChangeKind::Sessions) || crate::keep::shows(what)
}

/// A command of the session area the tabs send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Command {
    /// Keep a tab on the session, so it stays open while it holds nothing.
    Tab(SessionId),
    /// Focus the session: bind the caller to it.
    Attach(SessionId),
    /// Open a new, empty session and focus it.
    New,
    /// Open this demo in a new, untitled session and focus it (PLAT-60).
    Demo(DemoKind),
    /// Focus the demo and bring its shipped scripts back (SCR-13).
    ResetDemo(SessionId),
    /// Open the project at the path in a project window: in a new, empty session of the caller's, which the project
    /// takes the place of. The answer holds the project's session.
    OpenOwn(String),
    /// List the other sessions similar to the caller's, as the session `opened` just opened.
    Similar {
        /// The session opened.
        opened: SessionId,
    },
    /// Compare the projects of the sessions on one timeline, in a new session focused.
    Compare(Vec<SessionId>),
    /// Names the session's project: focuses the session, then renames it.
    Rename {
        /// The session.
        session: SessionId,
        /// The new name.
        name: String,
    },
    /// Gives the session's project a colour from the host's palette, by index.
    SetColour {
        /// The session.
        session: SessionId,
        /// The colour's entry of the host's palette.
        index: Index<Entry, u8>,
    },
}

/// What a finished call gives the tabs.
#[derive(Debug)]
pub(crate) enum Done {
    /// A read of the sessions.
    Read(Listed),
    /// A command ended: its answer, the similar sessions for [Command::Similar], or why it failed.
    Sent {
        /// The command.
        command: Command,
        /// The similar sessions, or why it failed.
        result: Result<Vec<SessionId>, String>,
    },
}

/// Reads the open sessions and the caller's.
pub(crate) fn read(api: Caller) -> impl Future<Output = Result<Done, Failed>> + Send + 'static {
    async move {
        let cx = api.cx();
        let current = api.session().current(&cx).await?.id;
        let list = api.session().list(&cx).await?;
        let tabs = list.into_inner().into_iter().map(|info| Tab { key: info.id.to_string(), info }).collect();
        Ok(Done::Read(Listed { tabs, current }))
    }
}

/// Sends `command`.
pub(crate) fn send(api: Caller, command: Command) -> impl Future<Output = Result<Done, Failed>> + Send + 'static {
    async move {
        let cx = api.cx();
        let area = api.session();
        let result = match &command {
            Command::Tab(id) => keep_tab(&api, *id).await.map(|()| Vec::new()),
            Command::Attach(id) => area.attach(&cx, *id).await.map(|()| Vec::new()).map_err(|e| e.to_string()),
            Command::New => {
                let name = MaxLen::<String, SESSION_NAME_MAX>::new(NEW_NAME.to_owned()).expect("the name is short");
                area.new(&cx, name).await.map(|_| Vec::new()).map_err(|e| e.to_string())
            }
            Command::Demo(which) => area.demo(&cx, Some(*which)).await.map(|_| Vec::new()).map_err(|e| e.to_string()),
            Command::ResetDemo(id) => reset_demo(&api, *id).await.map(|()| Vec::new()),
            Command::OpenOwn(path) => open_own(&api, path).await.map(|id| vec![id]),
            Command::Similar { .. } => area.similar(&cx).await.map(MaxLen::into_inner).map_err(|e| e.to_string()),
            Command::Compare(ids) => {
                let ids = MaxLen::<Vec<SessionId>, COMPARED_MAX>::new(ids.clone()).expect("at most COMPARED_MAX");
                area.compare(&cx, ids, AlignmentOwned::Wall).await.map(|_| Vec::new()).map_err(|e| e.to_string())
            }
            Command::Rename { session, name } => rename(&api, *session, name).await.map(|()| Vec::new()),
            Command::SetColour { session, index } => {
                area.set_colour(&cx, *session, *index).await.map(|()| Vec::new()).map_err(|e| e.to_string())
            }
        };
        Ok(Done::Sent { command, result })
    }
}

/// Keeps a tab of the caller on session `id`. One that closed since the read that showed it has none to keep: a project
/// opened from an empty session takes its place, as the file of the command line does while the first read is under way.
async fn keep_tab(api: &Caller, id: SessionId) -> Result<(), String> {
    let cx = api.cx();
    let Err(error) = api.session().tab(&cx, id).await else {
        return Ok(());
    };
    match api.session().list(&cx).await {
        Ok(open) if open.iter().all(|info| info.id != id) => Ok(()),
        _ => Err(error.to_string()),
    }
}

/// Binds the caller to `session`, then names its project `name`.
async fn rename(api: &Caller, session: SessionId, name: &str) -> Result<(), String> {
    let cx = api.cx();
    let name = MaxLen::<String, SESSION_NAME_MAX>::new(name.to_owned())
        .map_err(|error| format!("a name is at most {SESSION_NAME_MAX} bytes: {error}"))?;
    api.session().attach(&cx, session).await.map_err(|e| e.to_string())?;
    api.session().project().rename(&cx, name).await.map_err(|e| e.to_string())
}

/// Binds the caller to the demo `session`, then brings its shipped scripts back.
async fn reset_demo(api: &Caller, session: SessionId) -> Result<(), String> {
    let cx = api.cx();
    api.session().attach(&cx, session).await.map_err(|e| e.to_string())?;
    api.session().reset_demo(&cx).await.map_err(|e| e.to_string())
}

/// Opens the project at `path` from a new, empty session of the caller's, so it takes that one's place and leaves the
/// session the caller was on as it is; closes the empty one again when the project does not open.
async fn open_own(api: &Caller, path: &str) -> Result<SessionId, String> {
    let cx = api.cx();
    let area = api.session();
    let path = MaxLen::<String, PROJECT_PATH_MAX>::new(path.to_owned())
        .map_err(|error| format!("a path is at most {PROJECT_PATH_MAX} bytes: {error}"))?;
    let name = MaxLen::<String, SESSION_NAME_MAX>::new(NEW_NAME.to_owned()).expect("the name is short");
    area.new(&cx, name).await.map_err(|e| e.to_string())?;
    match area.open(&cx, ProjectPathOwned(path)).await {
        Ok(id) => Ok(id),
        Err(error) => {
            // An empty session closes without an ask; one that fails to close stays as a tab.
            let closed = area.project().close(&cx).await.map_err(|e| format!(", and its empty session stays open: {e}"));
            Err(format!("{error}{}", closed.err().unwrap_or_default()))
        }
    }
}

/// What a person reads for the demo `kind`.
fn demo_name(kind: &DemoKind) -> &'static str {
    match kind {
        DemoKind::RobotArm => "The robot demo",
        _ => "The demo project",
    }
}

impl What for Command {
    fn what(&self) -> String {
        match self {
            Self::Tab(id) => format!("Keeping a tab on {id}"),
            Self::Attach(id) => format!("Focusing {id}"),
            Self::New => "A new project".to_owned(),
            Self::Demo(kind) => demo_name(kind).to_owned(),
            Self::ResetDemo(id) => format!("Resetting the demo in {id}"),
            Self::OpenOwn(path) => format!("Opening {path} in a window of its own"),
            Self::Similar { opened } => format!("Comparing {opened} with the open ones"),
            Self::Compare(ids) => format!("Comparing {} sessions on one timeline", ids.len()),
            Self::Rename { session, name } => format!("Naming {session} {name}"),
            Self::SetColour { session, index } => format!("Giving {session} colour {}", index.get()),
        }
    }
}
