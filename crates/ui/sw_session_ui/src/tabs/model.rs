//! What the project tabs show, read through the command API, and the commands they send: every one through the gate
//! on the app's own connection, as the person at the window.

use std::future::Future;
use sw_api::sw_api_types::SessionId;
use sw_api::sw_session_api::{AlignmentOwned, COMPARED_MAX, ChangeKind, SESSION_NAME_MAX, SessionInfoOwned};
use sw_panels::Api;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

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
    /// List the other sessions similar to the caller's, as the session `opened` just opened.
    Similar {
        /// The session opened.
        opened: SessionId,
    },
    /// Compare the projects of the sessions on one timeline, in a new session focused.
    Compare(Vec<SessionId>),
}

impl Command {
    /// The command in words, for a notice.
    pub(crate) fn what(&self) -> String {
        match self {
            Self::Tab(id) => format!("Keeping a tab on session {id}"),
            Self::Attach(id) => format!("Focusing session {id}"),
            Self::New => "A new project".to_owned(),
            Self::Similar { opened } => format!("Comparing session {opened} with the open ones"),
            Self::Compare(ids) => format!("Comparing {} sessions on one timeline", ids.len()),
        }
    }
}

/// What a finished call gives the tabs.
#[derive(Debug)]
pub(crate) enum Done {
    /// A read of the sessions, or why it failed.
    Read(Result<Listed, String>),
    /// A command ended: its answer, the similar sessions for [Command::Similar], or why it failed.
    Sent {
        /// The command.
        command: Command,
        /// The similar sessions, or why it failed.
        result: Result<Vec<SessionId>, String>,
    },
}

/// Reads the open sessions and the caller's.
pub(crate) fn read(api: Api) -> impl Future<Output = Done> + Send + 'static {
    async move {
        let cx = CallContext::local();
        let listed = async {
            let current = api.session().current(&cx).await.map_err(|e| e.to_string())?.id;
            let list = api.session().list(&cx).await.map_err(|e| e.to_string())?;
            let tabs = list.into_inner().into_iter().map(|info| Tab { key: info.id.to_string(), info }).collect();
            Ok(Listed { tabs, current })
        };
        Done::Read(listed.await)
    }
}

/// Sends `command`.
pub(crate) fn send(api: Api, command: Command) -> impl Future<Output = Done> + Send + 'static {
    async move {
        let cx = CallContext::local();
        let area = api.session();
        let result = match &command {
            Command::Tab(id) => area.tab(&cx, *id).await.map(|()| Vec::new()).map_err(|e| e.to_string()),
            Command::Attach(id) => area.attach(&cx, *id).await.map(|()| Vec::new()).map_err(|e| e.to_string()),
            Command::New => {
                let name = MaxLen::<String, SESSION_NAME_MAX>::new(NEW_NAME.to_owned()).expect("the name is short");
                area.new(&cx, name).await.map(|_| Vec::new()).map_err(|e| e.to_string())
            }
            Command::Similar { .. } => area.similar(&cx).await.map(MaxLen::into_inner).map_err(|e| e.to_string()),
            Command::Compare(ids) => {
                let ids = MaxLen::<Vec<SessionId>, COMPARED_MAX>::new(ids.clone()).expect("at most COMPARED_MAX");
                area.compare(&cx, ids, AlignmentOwned::Wall).await.map(|_| Vec::new()).map_err(|e| e.to_string())
            }
        };
        Done::Sent { command, result }
    }
}
