//! The project tabs (PLAT-8): a tab per open session at the top of the window, the focused one the caller's.
//!
//! [`ProjectTabs`] reads the open sessions when the change feed tells of a change in them, and keeps a tab of the
//! window on each (`session.tab`), so an empty session stays open while the person looks at another. A click on a
//! tab binds the window to its session, and every panel follows, as they draw the caller's session. The `+` button
//! opens a new session. A tab's close goes through [`Keeper::close_tab`](crate::Keeper::close_tab), which asks first
//! when the session has unsaved changes. A session whose project another process writes carries a read-only tag.
//!
//! A tab's menu moves its project to an OS window of its own ([`OWN_WINDOW`]) and back ([`BACK`]), and gives its
//! project a colour (PLAT-8): a band on the tab, and through eventfull's project colours, on its lanes' heads and
//! source badge. The main window's tabs mark the sessions shown in a window of their own
//! ([`ProjectTabs::set_elsewhere`]); a project window's tabs show its one session ([`ProjectTabs::only`]).

mod model;

use model::{Command, Done, Listed};
use sw_api::sw_api_types::SessionId;
use sw_api::sw_session_api::{COMPARED_MAX, DemoKind, SESSION_NAME_MAX, SessionInfoOwned};
use sw_panels::{Api, Changes, Failed};
use sw_settings::SimilarOpens;
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::{Failure, Spec};
use ve_theme::topbar::{DocMenuEntry, DocTab, DocTabs};
use ve_theme::{Tokens, Tone};
use ww_si::units::Entry;
use ww_si::{Index, Millis};

use crate::notice::{Notice, What, send_command};

/// The `+` button's tooltip.
pub const NEW_PROJECT: &str = "New project";

/// The tab menu's entry that moves a project to an OS window of its own: its id and label.
pub const OWN_WINDOW: (&str, &str) = ("own_window", "Move to its own window");

/// The tab menu's entry that moves a project from its own window back to a tab of the main window: its id and label.
pub const BACK: (&str, &str) = ("back", "Back to the main window");

/// The tab menu's entry that brings the shipped scripts of a demo back (SCR-13): its id and label.
pub const RESET_DEMO: (&str, &str) = ("reset_demo", "Reset the demo");

/// What picking [RESET_DEMO] does.
const RESET_TOOLTIP: &str = "Brings the demo's shipped scripts back, with their places on the timeline. Tracks, comments and other \
     scripts stay; undo takes it back";

/// Why a project has nothing to reset.
const NO_TOUR: &str = "This project is no demo with a tour of scripts";

/// Why the main window's last tab stays.
pub const KEEPS_ONE: &str = "The main window keeps one project: open or make another first";

/// Why no tab moves out of a browser page.
const ONE_WINDOW: &str = "A browser page has one window";

/// The tab menu's colour entries (PLAT-8): each the host palette's index, its entry id and its label.
const COLOURS: [(Index<Entry, u8>, &str, &str); 5] = [
    (Index::new(0), "colour_0", "Violet"),
    (Index::new(1), "colour_1", "Teal"),
    (Index::new(2), "colour_2", "Blue"),
    (Index::new(3), "colour_3", "Pink"),
    (Index::new(4), "colour_4", "Lime"),
];

/// What picking a colour entry does.
const COLOUR_TOOLTIP: &str =
    "Bands this project's tab with this colour, and its lanes' heads and source badge when it compares with another";

/// The index into the host's palette a tab menu's entry `id` gives, `None` for an entry not about a colour.
pub fn colour_of(id: &str) -> Option<Index<Entry, u8>> {
    COLOURS.iter().find(|(_, entry, _)| *entry == id).map(|(index, _, _)| *index)
}

/// The tag of a session shown in a window of its own, and what a click on it does.
const ELSEWHERE: (&str, &str) = ("own window", "Shown in a window of its own: a click brings that window to the front");

/// Why a tab named for what stands in its session's place cannot be renamed.
const STANDS_IN: &str = "The demo loop plays in this empty project: New project or Close ends it, then name the project";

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
    feed: Feed<Done, Failed, Changes>,
    listed: Option<Listed>,
    read_error: Option<String>,
    /// The sessions a tab of the window is kept on, or asked for.
    tabbed: Vec<SessionId>,
    /// Whether these are a project window's tabs.
    own: bool,
    /// The one session a project window shows, `None` while its project opens and in the main window.
    only: Option<SessionId>,
    /// Whether a project window's caller was bound to its session yet.
    joined: bool,
    /// Whether a project window's session closed.
    ended: bool,
    /// The sessions shown in a window of their own, which the main window's strip marks.
    elsewhere: Vec<SessionId>,
    /// A session whose tab says another name than its own, and that name: the demo loop's over the empty session it
    /// plays in.
    stand_in: Option<(SessionId, &'static str)>,
    /// The demos that came with their tour as scripts, which can be reset.
    demos: Vec<SessionId>,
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
            own: false,
            only: None,
            joined: false,
            ended: false,
            elsewhere: Vec::new(),
            stand_in: None,
            demos: Vec::new(),
            similar_opens: SimilarOpens::default(),
            notices: Vec::new(),
        }
    }

    /// The tabs of a project window over `api`, the window's caller: its one session `id`, which they focus.
    pub fn only(api: Api, id: SessionId) -> Self {
        let mut tabs = Self { own: true, only: Some(id), ..Self::new(api) };
        tabs.send(Command::Attach(id));
        tabs
    }

    /// The tabs of a project window over `api`, the window's caller: the project at `path`, which they open in a new
    /// session or find open. The window ends when it cannot open.
    pub fn opening(api: Api, path: String) -> Self {
        let mut tabs = Self { own: true, ..Self::new(api) };
        tabs.send(Command::OpenOwn(path));
        tabs
    }

    /// The session of a project window, `None` for the main window's tabs. It follows the window's caller to another
    /// session, as when a project opens in the window.
    pub fn only_session(&self) -> Option<SessionId> {
        self.only
    }

    /// Whether a project window's caller is bound to its session: until then the window shows another.
    pub fn joined(&self) -> bool {
        self.joined
    }

    /// Whether a project window's session closed, so the window closes too.
    pub fn ended(&self) -> bool {
        self.ended
    }

    /// Whether session `id` is shown in a window of its own.
    pub fn is_elsewhere(&self, id: SessionId) -> bool {
        self.elsewhere.contains(&id)
    }

    /// Focuses the tab of session `id`: the window binds to it.
    pub fn focus(&mut self, id: SessionId) {
        self.send(Command::Attach(id));
    }

    /// Marks the sessions `ids` as shown in a window of their own.
    pub fn set_elsewhere(&mut self, ids: Vec<SessionId>) {
        self.elsewhere = ids;
    }

    /// The caller's session, once read.
    pub fn current(&self) -> Option<SessionId> {
        self.listed.as_ref().map(|listed| listed.current)
    }

    /// Whether session `id` was open at the last read; `None` before the first.
    pub fn is_open(&self, id: SessionId) -> Option<bool> {
        self.listed.as_ref().map(|listed| listed.tabs.iter().any(|tab| tab.info.id == id))
    }

    /// Whether the tabs, as last read, list session `id` and no session that closed since, as `open` says of each.
    pub fn lists(&self, id: SessionId, open: impl Fn(SessionId) -> bool) -> bool {
        self.is_open(id) == Some(true) && self.listed.iter().flat_map(|listed| &listed.tabs).all(|tab| open(tab.info.id))
    }

    /// The name of session `id`, once read.
    pub fn name_of(&self, id: SessionId) -> Option<&str> {
        let listed = self.listed.as_ref()?;
        listed.tabs.iter().find(|tab| tab.info.id == id).map(|tab| tab.info.name.as_str())
    }

    /// The saved path of session `id`, once read; `None` for one never saved.
    pub fn path_of(&self, id: SessionId) -> Option<&str> {
        let listed = self.listed.as_ref()?;
        let tab = listed.tabs.iter().find(|tab| tab.info.id == id)?;
        tab.info.path.as_ref().map(|path| path.0.as_str())
    }

    /// The newest tab of the main window that is none of `leaving`; `None` when there is none.
    pub fn other_than(&self, leaving: &[SessionId]) -> Option<SessionId> {
        let listed = self.listed.as_ref()?;
        let stays = |id: &SessionId| !leaving.contains(id) && !self.elsewhere.contains(id);
        listed.tabs.iter().rev().map(|tab| tab.info.id).find(stays)
    }

    /// The session of the project saved at `path`, once read; `None` when no tab has it.
    pub fn session_at(&self, path: &str) -> Option<SessionId> {
        let listed = self.listed.as_ref()?;
        let saved_there = |tab: &&model::Tab| tab.info.path.as_ref().is_some_and(|saved| saved.0.as_str() == path);
        listed.tabs.iter().find(saved_there).map(|tab| tab.info.id)
    }

    /// Focuses another tab of the main window than `leaving`, the newest not shown elsewhere; `false` when there is
    /// none.
    pub fn pick_other(&mut self, leaving: SessionId) -> bool {
        match self.other_than(&[leaving]) {
            Some(id) => {
                self.send(Command::Attach(id));
                true
            }
            None => false,
        }
    }

    /// Why the tab of session `id` cannot move to a window of its own, or `None` when it can.
    pub fn stays(&self, id: SessionId) -> Option<&'static str> {
        if cfg!(target_arch = "wasm32") {
            return Some(ONE_WINDOW);
        }
        let listed = self.listed.as_ref()?;
        let others = listed.tabs.iter().filter(|tab| tab.info.id != id && !self.elsewhere.contains(&tab.info.id));
        (others.count() == 0).then_some(KEEPS_ONE)
    }

    /// Names the tab of session `id` `name` in place of the session's own, such as the demo loop's while it plays in
    /// the session; `None` names every tab for its session.
    pub fn set_stand_in(&mut self, stand_in: Option<(SessionId, &'static str)>) {
        self.stand_in = stand_in;
    }

    /// Takes the open demos that came with their tour as scripts: [RESET_DEMO] is on for their tabs alone.
    pub fn set_demos(&mut self, demos: Vec<SessionId>) {
        self.demos = demos;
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
        for done in self.feed.poll(ctx, || sw_panels::run(api, Spec::read("session.tabs.read"), model::read)) {
            self.finish(done);
        }
        if let Some(error) = sw_panels::failed_read(&mut self.feed, ctx, RETRY) {
            self.read_error = Some(error);
        }
        std::mem::take(&mut self.notices)
    }

    /// The strip for the top bar; empty until the first read. The main window's has the `+` button and a tab per
    /// session, each with [`OWN_WINDOW`] and the colour entries in its menu; a project window's has its one tab, with
    /// [BACK] and the colour entries. `ui` resolves the colour band from the host's palette.
    pub fn strip(&self, ui: &egui::Ui) -> DocTabs<'_> {
        let strip = DocTabs::new().kind(KIND);
        let strip = if self.own {
            strip.menu(DocMenuEntry::new(BACK.0, BACK.1).tooltip("Moves the project back to a tab of the main window and closes this one"))
        } else {
            strip.new_button(NEW_PROJECT).menu(DocMenuEntry::new(OWN_WINDOW.0, OWN_WINDOW.1).tooltip(
                "Moves the project to an OS window of its own, with its pages and panels; closing that window brings \
                 it back here",
            ))
        };
        let strip = strip.menu(DocMenuEntry::new(RESET_DEMO.0, RESET_DEMO.1).tooltip(RESET_TOOLTIP));
        let strip = COLOURS
            .iter()
            .fold(strip, |strip, (_, id, label)| strip.menu(DocMenuEntry::new(id, label).tooltip(COLOUR_TOOLTIP)));
        let Some(listed) = &self.listed else {
            return strip;
        };
        let tokens = Tokens::of_ui(ui);
        let shown = listed.tabs.iter().filter(|tab| !self.own || self.only == Some(tab.info.id));
        let strip = shown.fold(strip, |strip, tab| strip.tab(self.tab(tab, &tokens)));
        match listed.tabs.iter().find(|tab| tab.info.id == listed.current) {
            Some(focused) => strip.focused(&focused.key),
            None => strip,
        }
    }

    /// The strip's tab of `tab`: its name or the one standing in for it, path, colour band, unsaved dot and tags, and
    /// why its menu's entry is off. `tokens` resolves the colour band from the host's palette.
    fn tab<'a>(&self, tab: &'a model::Tab, tokens: &Tokens) -> DocTab<'a> {
        let info = &tab.info;
        let path = info.path.as_ref().map_or("", |path| path.0.as_str());
        let stand_in = self.stand_in.filter(|(id, _)| *id == info.id).map(|(_, name)| name);
        let doc = DocTab::new(&tab.key, stand_in.unwrap_or(info.name.as_str())).path(path).dirty(info.unsaved);
        let doc = match info.colour.and_then(|index| tokens.colors.cat.get(usize::from(index.get()))) {
            Some(colour) => doc.color(*colour),
            None => doc,
        };
        let doc = COLOURS.iter().fold(doc, |doc, (index, id, _)| {
            if info.colour == Some(*index) {
                doc.menu_off(id, "Already this project's colour")
            } else {
                doc
            }
        });
        let doc = if stand_in.is_some() {
            doc.rename_off(STANDS_IN)
        } else {
            renaming(doc, info)
        };
        let doc = if info.read_only { doc.tag(READ_ONLY.0, READ_ONLY.1) } else { doc };
        let doc = if self.demos.contains(&info.id) {
            doc
        } else {
            doc.menu_off(RESET_DEMO.0, NO_TOUR)
        };
        let doc = if info.compares { doc.tag(COMPARISON.0, COMPARISON.1) } else { doc };
        if self.own {
            return doc;
        }
        if self.elsewhere.contains(&info.id) {
            return doc.tag(ELSEWHERE.0, ELSEWHERE.1).menu_off(OWN_WINDOW.0, "It is in a window of its own already");
        }
        match self.stays(info.id) {
            Some(reason) => doc.menu_off(OWN_WINDOW.0, reason),
            None => doc,
        }
    }

    /// Gives session `id`'s project colour `index` from the host's palette (PLAT-8); the tab menu's colour entries
    /// call this.
    pub fn set_colour(&mut self, id: SessionId, index: Index<Entry, u8>) {
        self.send(Command::SetColour { session: id, index });
    }

    /// Focuses the demo `id` and brings its shipped scripts back (SCR-13); the tab menu's entry [RESET_DEMO] calls this.
    pub fn reset_demo(&mut self, id: SessionId) {
        self.send(Command::ResetDemo(id));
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

    /// Names the project of the tab the strip names `key` `name`: an untitled one takes it, a saved one is renamed on
    /// disk (`session.project.rename`).
    pub fn rename(&mut self, key: &str, name: &str) {
        match self.session_of(key) {
            Some(session) => self.send(Command::Rename { session, name: name.to_owned() }),
            None => self.notice(Tone::Warn, format!("The tab {key} is gone: its session closed")),
        }
    }

    /// Opens a new, empty session in a tab of its own and focuses it.
    pub fn open_new(&mut self) {
        self.send(Command::New);
    }

    /// Opens the demo `which` in a new, untitled session and focuses it (PLAT-60).
    pub fn open_demo(&mut self, which: DemoKind) {
        self.send(Command::Demo(which));
    }

    fn send(&mut self, command: Command) {
        send_command((&mut self.feed, &mut self.notices), &self.api, "session.tabs.send", command, model::send);
    }

    fn notice(&mut self, tone: Tone, text: String) {
        self.notices.push(Notice::new(tone, text));
    }

    fn finish(&mut self, done: Result<Done, Failure<Failed>>) {
        match done {
            Ok(Done::Read(listed)) => self.listed_now(listed),
            Ok(Done::Sent { command, result }) => self.answered(command, result),
            Err(failure) => self.notice(Tone::Crit, format!("A command failed: {failure}")),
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
        // The main window's tabs keep every session open; a project window's leave it to them.
        if self.own {
            return self.follow_only(listed);
        }
        self.listed = Some(listed);
        for id in new {
            self.tabbed.push(id);
            self.send(Command::Tab(id));
        }
        if let Some(opened) = opened.filter(|_| self.similar_opens == SimilarOpens::Compare) {
            self.send(Command::Similar { opened });
        }
    }

    /// A read of a project window's tabs, which show their one session: the window joins it, follows its caller to
    /// another session, or ends with it.
    fn follow_only(&mut self, listed: Listed) {
        let Some(only) = self.only else {
            self.listed = Some(listed);
            return;
        };
        if listed.current == only {
            self.joined = true;
        } else if self.joined {
            if listed.tabs.iter().any(|tab| tab.info.id == only) {
                self.only = Some(listed.current);
            } else {
                self.ended = true;
            }
        }
        self.listed = Some(listed);
    }

    /// A command ended: a failure is a notice; a similar project opened while comparing is wanted is compared with
    /// the sessions like it.
    fn answered(&mut self, command: Command, result: Result<Vec<SessionId>, String>) {
        match (result, &command) {
            (Err(error), Command::Tab(id)) => {
                self.tabbed.retain(|tabbed| tabbed != id);
                self.notice(Tone::Crit, format!("{} failed: {error}", command.what()));
            }
            (Err(error), Command::OpenOwn(_)) => {
                self.ended = true;
                self.notice(Tone::Crit, format!("{} failed: {error}", command.what()));
            }
            (Err(error), _) => self.notice(Tone::Crit, format!("{} failed: {error}", command.what())),
            (Ok(opened), Command::OpenOwn(_)) => {
                self.only = opened.first().copied();
                // A read handed out in the same frame before this answer may already show the opened session.
                if let Some(listed) = self.listed.take() {
                    self.follow_only(listed);
                }
            }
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
            tab.map_or_else(|| id.to_string(), |tab| tab.info.name.as_str().to_owned())
        };
        ids.iter().map(name).collect::<Vec<_>>().join(", ")
    }
}

/// `doc` that the person can rename in place, or says why not: a comparison takes its name from its projects, a
/// project another process writes is read-only, and a page cannot rename the file it writes.
fn renaming<'a>(doc: DocTab<'a>, info: &SessionInfoOwned) -> DocTab<'a> {
    if info.compares {
        doc.rename_off("A comparison is named for the projects it compares")
    } else if info.read_only {
        doc.rename_off("Another Scopewright writes this project: it is read-only")
    } else if cfg!(target_arch = "wasm32") && info.path.is_some() {
        doc.rename_off("A browser page cannot rename the project's file: use Save as")
    } else {
        doc.renamable(SESSION_NAME_MAX)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use im_promise::{Runtime, Settings as PromiseSettings, Wake};
    use std::sync::Arc;
    use sw_actors::{Actors, Settings};
    use sw_api::ScopewrightDyn;
    use sw_commands::Commands;
    use sw_session_host::{Clock as _, SystemClock, Threads};

    /// The commands of an app that just started, with one empty session.
    fn served() -> Arc<dyn ScopewrightDyn> {
        let clock = Arc::new(SystemClock::new());
        let actors = Actors::new("roman", Settings::default(), clock.now()).expect("the person joins");
        Arc::new(Commands::new(Arc::new(actors), clock, Arc::new(Threads), [7; 16]).served())
    }

    /// A project window's tabs opening a project, and a read of the sessions as the window's caller sees them now.
    fn opening() -> (ProjectTabs, Listed) {
        let served = served();
        let (runtime, _manual) = Runtime::manual(Wake::None, PromiseSettings::default());
        let tabs = ProjectTabs::opening(sw_api::Caller::local(served.clone()).promises(runtime), "/p/bench.wwt".to_owned());
        let Ok(Done::Read(listed)) = futures_lite::future::block_on(model::read(sw_api::Caller::local(served))) else {
            panic!("the sessions read");
        };
        (tabs, listed)
    }

    /// A project opened from the empty session closes it between the read that showed it and the call for its tab.
    #[test]
    fn a_session_that_closed_since_the_read_needs_no_tab() {
        let served = served();
        let (runtime, _manual) = Runtime::manual(Wake::None, PromiseSettings::default());
        let mut tabs = ProjectTabs::new(sw_api::Caller::local(served.clone()).promises(runtime));
        let caller = || sw_api::Caller::local(served.clone());
        let done = futures_lite::future::block_on(async {
            let Ok(Done::Read(before)) = model::read(caller()).await else {
                panic!("the sessions read")
            };
            let made = model::send(caller(), Command::New).await;
            assert!(matches!(made, Ok(Done::Sent { result: Ok(_), .. })), "{made:?}");
            let open = caller().session().list(&caller().cx()).await.expect("the sessions");
            assert!(open.iter().all(|info| info.id != before.current), "the new one took the place of the empty one");
            model::send(caller(), Command::Tab(before.current)).await
        });
        let Ok(done) = done else { panic!("the command ends") };
        tabs.finish(Ok(done));
        assert!(tabs.notices.is_empty(), "{:?}", tabs.notices);
    }

    #[test]
    fn a_tab_that_fails_is_told_with_its_session_named_once() {
        let (mut tabs, listed) = opening();
        let result = Err("too many".to_owned());
        tabs.finish(Ok(Done::Sent { command: Command::Tab(listed.current), result }));
        let told: Vec<&str> = tabs.notices.iter().map(|notice| notice.text.as_str()).collect();
        assert_eq!(told, ["Keeping a tab on session 1 failed: too many"]);
    }

    #[test]
    fn a_window_joins_the_project_it_opened_when_the_read_came_first() {
        let (mut tabs, listed) = opening();
        let current = listed.current;
        // The read and the open's answer end in one frame, which hands out the read first.
        tabs.finish(Ok(Done::Read(listed)));
        let command = Command::OpenOwn("/p/bench.wwt".to_owned());
        tabs.finish(Ok(Done::Sent { command, result: Ok(vec![current]) }));
        assert_eq!(tabs.only_session(), Some(current));
        assert!(tabs.joined(), "the read already showed the caller on the opened session");
    }

    #[test]
    fn a_window_waits_for_a_read_after_the_open_when_the_read_came_before_it() {
        let (mut tabs, listed) = opening();
        let opened = SessionId(listed.current.0 + 1);
        tabs.finish(Ok(Done::Read(listed)));
        let command = Command::OpenOwn("/p/bench.wwt".to_owned());
        tabs.finish(Ok(Done::Sent { command, result: Ok(vec![opened]) }));
        assert!(!tabs.joined(), "the read showed the caller elsewhere");
        assert!(!tabs.ended(), "the window waits for the next read");
    }
}
