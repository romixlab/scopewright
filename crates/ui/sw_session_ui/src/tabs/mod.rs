//! The project tabs (PLAT-8): a tab per open session at the top of the window, the focused one the caller's.
//!
//! [`ProjectTabs`] reads the open sessions when the change feed tells of a change in them, and keeps a tab of the
//! window on each (`session.tab`), so an empty session stays open while the person looks at another. A click on a
//! tab binds the window to its session, and every panel follows, as they draw the caller's session. The `+` button
//! opens a new session. A tab's close goes through [`Keeper::close_tab`](crate::Keeper::close_tab), which asks first
//! when the session has unsaved changes. A session whose project another process writes carries a read-only tag.

mod model;

use model::{Command, Done, Listed};
use sw_api::sw_api_types::SessionId;
use sw_api::sw_session_api::COMPARED_MAX;
use sw_panels::{Api, Changes};
use sw_settings::SimilarOpens;
use ve_basics::calls::Feed;
use ve_theme::Tone;
use ve_theme::topbar::{DocTab, DocTabs};
use ww_si::Millis;

use crate::notice::{Notice, send_or_notice};

/// The `+` button's tooltip.
pub const NEW_PROJECT: &str = "New project";

/// What the tabs are, as the fold's menu names them.
const KIND: &str = "projects";

/// The tag of a read-only session, and why.
const READ_ONLY: (&str, &str) = (
    "read-only",
    "Another process writes this project: it follows the file as it grows and refuses every change",
);

/// The tag of a comparison's tab, and what it is.
const COMPARISON: (&str, &str) = (
    "compare",
    "A comparison: the projects it compares on one timeline, lined up, each in lanes of its own. A marker or comment \
     on one project's tracks goes into that project",
);

/// How long after a failed read the tabs read again.
const RETRY: Millis<u32> = Millis::new(1_000);

/// The project tabs: a tab per open session.
pub struct ProjectTabs {
    api: Api,
    feed: Feed<Done, Changes>,
    listed: Option<Listed>,
    read_error: Option<String>,
    /// The sessions a tab of the window is kept on, or asked for.
    tabbed: Vec<SessionId>,
    similar_opens: SimilarOpens,
    notices: Vec<Notice>,
}

impl ProjectTabs {
    /// The tabs over `api`, the command API behind its gate.
    pub fn new(api: Api) -> Self {
        Self {
            feed: sw_panels::following(api.clone(), model::shows),
            api,
            listed: None,
            read_error: None,
            tabbed: Vec::new(),
            similar_opens: SimilarOpens::default(),
            notices: Vec::new(),
        }
    }

    /// Opens a project similar to an open one as `opens` says: the setting `projects.similar_opens`.
    pub fn set_similar_opens(&mut self, opens: SimilarOpens) {
        self.similar_opens = opens;
    }

    /// Takes the answers of finished reads and commands, and reads when the sessions changed; never blocks. Call it
    /// once per frame, before the strip is built. Gives the notices since the last call: a command that failed, a
    /// similar project opened in a tab.
    pub fn poll(&mut self, ctx: &egui::Context) -> Vec<Notice> {
        let api = &self.api;
        for done in self.feed.poll(ctx, || model::read(api.clone())) {
            self.finish(ctx, done);
        }
        std::mem::take(&mut self.notices)
    }

    /// The strip for the top bar; empty until the first read.
    pub fn strip(&self) -> DocTabs<'_> {
        let strip = DocTabs::new().kind(KIND).new_button(NEW_PROJECT);
        let Some(listed) = &self.listed else {
            return strip;
        };
        let strip = listed.tabs.iter().fold(strip, |strip, tab| {
            let info = &tab.info;
            let path = info.path.as_ref().map_or("", |path| path.0.as_str());
            let doc = DocTab::new(&tab.key, info.name.as_str()).path(path).dirty(info.unsaved);
            let doc = if info.read_only { doc.tag(READ_ONLY.0, READ_ONLY.1) } else { doc };
            let doc = if info.compares { doc.tag(COMPARISON.0, COMPARISON.1) } else { doc };
            strip.tab(doc)
        });
        match listed.tabs.iter().find(|tab| tab.info.id == listed.current) {
            Some(focused) => strip.focused(&focused.key),
            None => strip,
        }
    }

    /// Why the tabs show no session, when the last read failed.
    pub fn read_error(&self) -> Option<&str> {
        self.read_error.as_deref()
    }

    /// The session of the tab the strip names `key`.
    pub fn session_of(&self, key: &str) -> Option<SessionId> {
        self.listed.as_ref()?.find(key).map(|tab| tab.info.id)
    }

    /// Focuses the tab the strip names `key`: the window binds to its session.
    pub fn pick(&mut self, key: &str) {
        match self.session_of(key) {
            Some(id) if self.listed.as_ref().is_some_and(|listed| listed.current != id) => self.send(Command::Attach(id)),
            Some(_) => {}
            None => self.notice(Tone::Warn, format!("The tab {key} is gone: its session closed")),
        }
    }

    /// Opens a new, empty session in a tab of its own and focuses it.
    pub fn open_new(&mut self) {
        self.send(Command::New);
    }

    fn send(&mut self, command: Command) {
        let what = command.what();
        send_or_notice(&mut self.feed, model::send(self.api.clone(), command), what, &mut self.notices);
    }

    fn notice(&mut self, tone: Tone, text: String) {
        self.notices.push(Notice { tone, text });
    }

    fn finish(&mut self, ctx: &egui::Context, done: Done) {
        match done {
            Done::Read(Ok(listed)) => self.listed_now(listed),
            Done::Read(Err(error)) => {
                self.read_error = Some(error);
                self.feed.read_within(ctx, RETRY.into());
            }
            Done::Sent { command, result } => self.answered(command, result),
        }
    }

    /// A read of the sessions: a tab on each new one, and the similar check for one the window just opened.
    fn listed_now(&mut self, listed: Listed) {
        self.read_error = None;
        let opened = self
            .listed
            .as_ref()
            .filter(|before| before.tabs.iter().all(|tab| tab.info.id != listed.current))
            .map(|_| listed.current);
        self.tabbed.retain(|id| listed.tabs.iter().any(|tab| tab.info.id == *id));
        let new: Vec<SessionId> = listed.tabs.iter().map(|tab| tab.info.id).filter(|id| !self.tabbed.contains(id)).collect();
        self.listed = Some(listed);
        for id in new {
            self.tabbed.push(id);
            self.send(Command::Tab(id));
        }
        if let Some(opened) = opened.filter(|_| self.similar_opens == SimilarOpens::Compare) {
            self.send(Command::Similar { opened });
        }
    }

    /// A command ended: a failure is a notice; a similar project opened while comparing is wanted is compared with
    /// the sessions like it.
    fn answered(&mut self, command: Command, result: Result<Vec<SessionId>, String>) {
        match (result, &command) {
            (Err(error), Command::Tab(id)) => {
                self.tabbed.retain(|tabbed| tabbed != id);
                self.notice(Tone::Crit, format!("{} failed: {error}", command.what()));
            }
            (Err(error), _) => self.notice(Tone::Crit, format!("{} failed: {error}", command.what())),
            (Ok(similar), Command::Similar { opened }) if !similar.is_empty() => {
                let names = self.names(&similar);
                let text = format!("{} is like {names}: comparing them on one timeline", self.names(&[*opened]));
                self.notice(Tone::Accent, text);
                let mut compared: Vec<SessionId> = similar.into_iter().take(COMPARED_MAX - 1).collect();
                compared.push(*opened);
                self.send(Command::Compare(compared));
            }
            (Ok(_), _) => {}
        }
    }

    /// The names of the sessions `ids`, joined.
    fn names(&self, ids: &[SessionId]) -> String {
        let name = |id: &SessionId| {
            let tab = self.listed.as_ref().and_then(|listed| listed.tabs.iter().find(|tab| tab.info.id == *id));
            tab.map_or_else(|| format!("session {id}"), |tab| tab.info.name.as_str().to_owned())
        };
        ids.iter().map(name).collect::<Vec<_>>().join(", ")
    }
}
