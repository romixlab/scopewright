//! A link to a place in a recording, opened (PLAT-86): given on the command line, by the system for a `scopewright:` address,
//! in a browser page's address or typed after File, Open link….
//!
//! A link comes from anyone. It runs nothing, saves nothing and changes no project. Its project is looked for among the open
//! ones, then among those opened here before; only then does the file it names count, and that is opened once the person saw
//! its whole path and agreed. Without the project the person is told which one is missing, and the link waits while they
//! find it.

mod ask;
#[cfg(not(target_arch = "wasm32"))]
mod local;
mod model;

pub use ask::{AGREE_TITLE, DONT_OPEN, FIND, LINK_FIELD, MISSING_TITLE, OPEN_IT, TYPE_TITLE};

use ask::{Answer, LinkAsk};
use core::time::Duration;
use eframe::egui;
use model::{Found, LayoutSays};
use std::path::PathBuf;
use sw_address::{Place, Read};
use sw_api::sw_api_types::{ProjectId, SessionId};
use sw_commands::Commands;
use sw_panels::{Api, Failed, Started};
use sw_session_ui::Notice;
use ve_basics::actions::Action;
use ve_theme::Tone;
use wire_weaver::call::BoxFuture;

/// The File menu's Open link….
pub(crate) const OPEN: &str = "links.open";
/// The button of the message about a link's layout.
const LOAD_LAYOUT: &str = "links.load_layout";
/// How long a link waits for its project once the person looks for it: one opened much later does not jump by itself.
const WAIT: Duration = Duration::from_secs(600);

/// The File menu's Open link….
pub(crate) fn action() -> Action {
    Action::new(OPEN, "Open link…")
        .group("File")
        .order(10)
        .help("Open a recording at the place a link names: paste the link that Copy link made")
}

/// Where the link given last stands.
enum Stage {
    /// There is none.
    Idle,
    /// The person types one.
    Typing(LinkAsk),
    /// Its project is not looked for yet.
    Given(Place),
    /// Its project is looked for or opened.
    Busy(Place),
    /// The person is asked whether the file it names is opened.
    Agree { place: Place, path: String },
    /// Its project is not here, with what else there is to say.
    Missing { place: Place, why: Option<String> },
    /// The person looks for the project, since this time of egui; `focused` was in front when it was read last.
    Waiting { place: Place, focused: SessionId, since: f64 },
}

impl Stage {
    /// The project that would end this stage by being open.
    fn waits_for(&self) -> Option<ProjectId> {
        match self {
            Self::Given(place) | Self::Agree { place, .. } | Self::Missing { place, .. } | Self::Waiting { place, .. } => {
                Some(place.project)
            }
            Self::Idle | Self::Typing(_) | Self::Busy(_) => None,
        }
    }

    /// The link's place, taken out.
    fn into_place(self) -> Option<Place> {
        match self {
            Self::Given(place)
            | Self::Busy(place)
            | Self::Agree { place, .. }
            | Self::Missing { place, .. }
            | Self::Waiting { place, .. } => Some(place),
            Self::Idle | Self::Typing(_) => None,
        }
    }
}

/// The links a window opens, one at a time: a later one takes the place of the one before.
pub(crate) struct Links {
    api: Api,
    commands: Commands,
    stage: Stage,
    /// Which link an answer is for.
    serial: u64,
    calls: Started<(u64, Found)>,
    layouts: Started<LayoutSays>,
    /// The layout a message offers to load.
    offered: Option<String>,
    /// The project files on their way from the page's own server.
    fetches: Started<PathBuf>,
    fetched: Vec<PathBuf>,
    /// A session shown in a window of its own, to bring to the front.
    raise: Option<SessionId>,
    /// A link to a project shared by another PC (SHR-2), for the window to ask about.
    shared: Option<String>,
    notices: Vec<Notice>,
}

impl Links {
    /// The links of the window of `commands`, which calls on `api`.
    pub(crate) fn new(commands: &Commands, api: Api) -> Self {
        Self {
            api,
            commands: commands.clone(),
            stage: Stage::Idle,
            serial: 0,
            calls: Started::new(),
            layouts: Started::new(),
            offered: None,
            fetches: Started::new(),
            fetched: Vec::new(),
            raise: None,
            shared: None,
            notices: Vec::new(),
        }
    }

    /// Opens the window that asks for a link.
    pub(crate) fn ask(&mut self) {
        // an answer on its way is of the link before
        self.serial = self.serial.wrapping_add(1);
        self.stage = Stage::Typing(LinkAsk::default());
    }

    /// Opens the link `text`; one that is none is a warning.
    pub(crate) fn open(&mut self, text: &str) {
        if sw_share_ui::is_link(text) {
            // a command line is no place for its secret, and nothing connects unless the person pastes the link
            return self.warn("A link to a shared project opens by File, Open link… alone".to_owned());
        }
        match sw_address::read(text) {
            Ok(read) => self.take(read),
            Err(why) => self.warn(format!("The link was not opened: {why}")),
        }
    }

    /// Takes the link `read` in place of the one before.
    fn take(&mut self, read: Read) {
        self.serial = self.serial.wrapping_add(1);
        for note in read.notes {
            self.warn(format!("Not all of the link is used: {note}"));
        }
        self.stage = Stage::Given(read.place);
    }

    /// Opens the project file that `file` gives once it is there, such as one a page reads from its own server. A link given
    /// too waits for it.
    pub(crate) fn fetch(&mut self, file: BoxFuture<'static, Result<PathBuf, String>>) {
        let started = self
            .fetches
            .start(|| sw_panels::spawn(&self.api, "links.fetch", |_| async move { file.await.map_err(Failed::new) }));
        if let Err(full) = started {
            self.warn(format!("The page's project was not opened: {full}"));
        }
    }

    /// The files that came since the last call, for the window to open.
    pub(crate) fn take_fetched(&mut self) -> Vec<PathBuf> {
        core::mem::take(&mut self.fetched)
    }

    /// The session to bring to the front, once: its window shows it, not this one.
    pub(crate) fn take_raise(&mut self) -> Option<SessionId> {
        self.raise.take()
    }

    /// The link to a shared project that the person typed, once.
    pub(crate) fn take_shared(&mut self) -> Option<String> {
        self.shared.take()
    }

    /// Goes on with the link and never waits; what there is to tell. `is_elsewhere` says whether a session is shown in a window
    /// of its own. Call it once a frame.
    pub(crate) fn poll(&mut self, ctx: &egui::Context, is_elsewhere: impl Fn(SessionId) -> bool) -> Vec<Notice> {
        self.poll_fetches(ctx);
        for done in self.calls.poll() {
            match done {
                Ok((serial, found)) if serial == self.serial => self.found(found),
                // of a link that another took the place of
                Ok(_) => {}
                Err(why) => self.give_up(&why.to_string()),
            }
        }
        for says in self.layouts.poll() {
            self.hear_layout(says.map_err(|why| why.to_string()));
        }
        match self.stage.waits_for().and_then(|project| self.commands.session_of_project(project)) {
            Some(session) => self.reach(session, is_elsewhere(session)),
            None => self.look_on(ctx),
        }
        core::mem::take(&mut self.notices)
    }

    /// Takes the files that came. A link that found no project waits for the one just opened.
    fn poll_fetches(&mut self, ctx: &egui::Context) {
        for file in self.fetches.poll() {
            match file {
                Ok(file) => {
                    self.fetched.push(file);
                    if matches!(self.stage, Stage::Missing { .. }) {
                        self.wait(ctx);
                    }
                }
                Err(why) => self.warn(format!("The page's project was not opened: {why}")),
            }
        }
    }

    /// Looks for the project of a link just given, and follows the wait for one the person looks for.
    fn look_on(&mut self, ctx: &egui::Context) {
        match core::mem::replace(&mut self.stage, Stage::Idle) {
            Stage::Given(place) => {
                let project = place.project;
                self.stage = Stage::Busy(place);
                let commands = self.commands.clone();
                self.call(move |caller| Box::pin(async move { model::find(&commands, &caller, project).await }));
            }
            Stage::Waiting { place, focused, since } => {
                if ctx.input(|input| input.time) - since > WAIT.as_secs_f64() {
                    let name = ask::project_name(&place);
                    self.warn(format!("The link no longer waits for the project {name}: open it again"));
                    return;
                }
                let now = self.commands.focused();
                if now != focused {
                    self.tell_other(now, &place);
                }
                self.stage = Stage::Waiting { place, focused: now, since };
            }
            stage => self.stage = stage,
        }
    }

    /// Says that the project of `session`, which came to the front, is not the one of `place`.
    fn tell_other(&mut self, session: SessionId, place: &Place) {
        let saved = self.commands.session_info(session).filter(|info| info.path.is_some());
        if let Some(info) = saved {
            let (other, name) = (info.name.as_str(), ask::project_name(place));
            self.warn(format!("{other} is another project than the link's, which is {name}: the link still waits for it"));
        }
    }

    /// Starts `make` for the link given last.
    fn call(&mut self, make: impl FnOnce(sw_api::Caller) -> BoxFuture<'static, Found>) {
        let serial = self.serial;
        let started = self.calls.start(|| {
            sw_panels::spawn(&self.api, "links.find", |caller| {
                let found = make(caller);
                async move { Ok((serial, found.await)) }
            })
        });
        if let Err(full) = started {
            self.missing(Some(format!("it was not looked for: {full}")));
        }
    }

    /// Goes on with what the look or the open `found`.
    fn found(&mut self, found: Found) {
        match found {
            Found::Open(session) => self.show(session),
            Found::Nowhere(why) => self.not_known(why),
            Found::Refused(why) => self.missing(Some(why)),
            Found::Stuck(why) => self.give_up(&why),
        }
    }

    /// The project is neither open nor known here: asks about the file the link names, when that may be opened at all.
    fn not_known(&mut self, why: Option<String>) {
        let Some(place) = core::mem::replace(&mut self.stage, Stage::Idle).into_place() else {
            return;
        };
        self.stage = match model::file_named(&place) {
            Some(Ok(path)) => Stage::Agree { place, path },
            Some(Err(refused)) => Stage::Missing { place, why: Some(refused) },
            None => Stage::Missing { place, why },
        };
    }

    /// Says that the project is missing, and `why` the last try did not find it.
    fn missing(&mut self, why: Option<String>) {
        if let Some(place) = core::mem::replace(&mut self.stage, Stage::Idle).into_place() {
            self.stage = Stage::Missing { place, why };
        }
    }

    /// Ends the link, and says why.
    fn give_up(&mut self, why: &str) {
        self.stage = Stage::Idle;
        self.warn(format!("The link was not followed: {why}"));
    }

    /// The project is open in `session`: brings that to the front, by its window when `is_elsewhere`, and shows the place.
    fn reach(&mut self, session: SessionId, is_elsewhere: bool) {
        if is_elsewhere {
            self.raise = Some(session);
            return self.show(session);
        }
        if self.commands.focused() == session {
            return self.show(session);
        }
        if let Some(place) = core::mem::replace(&mut self.stage, Stage::Idle).into_place() {
            self.stage = Stage::Busy(place);
            self.call(move |caller| Box::pin(async move { model::attach(&caller, session).await }));
        }
    }

    /// Shows the place in `session`, which ends the link.
    fn show(&mut self, session: SessionId) {
        let Some(place) = core::mem::replace(&mut self.stage, Stage::Idle).into_place() else {
            return;
        };
        match self.commands.show_lasting(session, &place) {
            Ok(notes) => notes.into_iter().for_each(|note| self.warn(note)),
            Err(why) => return self.warn(format!("The place of the link is not shown: {why}")),
        }
        if let Some(name) = place.layout {
            let look = |caller: sw_api::Caller| async move { model::layout(&caller, name).await };
            if self.layouts.start(|| sw_panels::spawn(&self.api, "links.layout", look)).is_err() {
                self.warn("The layout of the link was not looked for: too many are".to_owned());
            }
        }
    }

    /// Offers the layout of a link, or says that there is none: a link changes no layout by itself.
    fn hear_layout(&mut self, says: Result<LayoutSays, String>) {
        match says {
            Ok(LayoutSays::Loaded) => {}
            Ok(LayoutSays::Offered(name)) => {
                let text = format!("The link was made in the layout {}", sw_panels::shown(&name));
                self.offered = Some(name);
                let offer = Some(("Load it", LOAD_LAYOUT));
                self.notices.push(Notice { offer, ..Notice::new(Tone::Neutral, text) });
            }
            Ok(LayoutSays::Gone(name)) => {
                self.warn(format!("The link was made in the layout {}, which is not on this PC", sw_panels::shown(&name)));
            }
            Err(why) => self.warn(format!("The layout of the link was not loaded: {why}")),
        }
    }

    /// Follows the button `action` of a message, when it is one of a link's.
    pub(crate) fn follow(&mut self, action: &str) {
        if action != LOAD_LAYOUT {
            return;
        }
        let Some(name) = self.offered.take() else { return };
        let load = |caller: sw_api::Caller| async move { model::load(&caller, name).await };
        if self.layouts.start(|| sw_panels::spawn(&self.api, "links.load", load)).is_err() {
            self.warn("The layout was not loaded: too many are asked for".to_owned());
        }
    }

    /// Draws the window that the link needs now. `true` when the person wants to find its project: the caller asks for a file,
    /// which cannot be done for the reason `blocked`.
    pub(crate) fn ui(&mut self, ctx: &egui::Context, blocked: Option<&'static str>) -> bool {
        let answer = match &mut self.stage {
            Stage::Typing(ask) => ask.ui(ctx),
            Stage::Agree { place, path } => ask::agree_ui(ctx, (&*place, path.as_str()), blocked),
            // the page's project is still on its way, and may be the one
            Stage::Missing { place, why } if self.fetches.is_empty() => ask::missing_ui(ctx, (&*place, why.as_deref()), blocked),
            _ => None,
        };
        let Some(answer) = answer else { return false };
        ctx.request_repaint();
        match answer {
            Answer::Close => self.stage = Stage::Idle,
            Answer::Link(read) => self.take(*read),
            Answer::Shared(link) => {
                self.stage = Stage::Idle;
                self.shared = Some(link);
            }
            Answer::Open => self.open_agreed(),
            Answer::Find => {
                self.wait(ctx);
                return true;
            }
        }
        false
    }

    /// Opens the file the person agreed to.
    fn open_agreed(&mut self) {
        let Stage::Agree { place, path } = core::mem::replace(&mut self.stage, Stage::Idle) else {
            return;
        };
        let project = place.project;
        self.stage = Stage::Busy(place);
        let commands = self.commands.clone();
        self.call(move |caller| Box::pin(async move { model::open_agreed(&commands, &caller, (path, project)).await }));
    }

    /// Waits for the person to open the project.
    fn wait(&mut self, ctx: &egui::Context) {
        if let Some(place) = core::mem::replace(&mut self.stage, Stage::Idle).into_place() {
            let since = ctx.input(|input| input.time);
            self.stage = Stage::Waiting { place, focused: self.commands.focused(), since };
        }
    }

    fn warn(&mut self, text: String) {
        self.notices.push(Notice::new(Tone::Warn, text));
    }
}
