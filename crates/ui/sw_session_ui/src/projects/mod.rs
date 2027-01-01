//! The File menu's project commands (PLAT-8): Save as… asks for a name and a folder in the system's save dialog, Open
//! projects folder shows the folder in the system's file manager, and Recent lists the projects saved and the untitled
//! ones autosaved (PLAT-20), newest first, each marked which it is. In a browser page Save as asks in the browser's
//! dialog, or where there is none for the file's name in a window of the app, and downloads (PLAT-6).
//!
//! Every step is a command of the session area, sent through the gate as the person at the window:
//! `session.project.save_as`, `session.open_projects_folder`, `session.recent` and `session.open`; so an agent can do
//! the same.

mod model;
mod name;

use crate::keep::{SAVE_AS, file_action};
use crate::notice::{Notice, Reads, poll_reads, send_or_notice};
use crate::open::{NO_DIALOG, Picker};
use crate::saves::Saves;
use model::Done;
pub(crate) use model::opened;
use name::NameAsk;
use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use sw_api::Caller;
use sw_api::sw_api_types::SessionId;
use sw_api::sw_session_api::RecentKind;
use sw_api::sw_session_api::RecentProjectOwned;
use sw_panels::{Api, Failed};
use ve_basics::actions::{Action, DynamicEntry, DynamicMenu};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::Failure;
use ve_theme::Tone;
use ww_si::Secs;

pub use name::{DOWNLOAD, NAME_CANCEL, NAME_FIELD, NAME_TITLE};

/// The File menu's Open projects folder.
pub const OPEN_FOLDER: &str = "session.open_projects_folder";

/// The id of the File, Recent menu; a pick fires it with the project's path as the key.
pub const RECENT: &str = "session.recent";

/// How often the recent projects are read again, besides after a save or an open.
const PERIOD: Secs<u32> = Secs::new(10);

/// The File menu's Save as… and Open projects folder, where a save works as `saves` says.
pub fn actions(saves: Saves) -> [Action; 2] {
    [
        file_action(SAVE_AS, "Save as…", 21).keys(&["Ctrl+Shift+S"]).help(saves.save_as_help()),
        file_action(OPEN_FOLDER, "Open projects folder", 22).help("Show the folder the projects are saved to in the system's file manager"),
    ]
}

/// The File menu's project commands and the list of recent projects.
pub struct Projects {
    api: Api,
    picker: Option<Arc<dyn Picker>>,
    feed: Feed<Done, Failed>,
    recent: Vec<RecentProjectOwned>,
    read_error: Option<String>,
    notices: Vec<Notice>,
    /// The sessions saved since the app took them.
    saved: Vec<SessionId>,
    /// The window that asks for a download's name, while it is open.
    name: Option<NameAsk>,
}

impl Projects {
    /// The commands over `api`, the command API behind its gate, asking through `picker`; with none, the dialog is off.
    pub fn new(api: Api, picker: Option<Arc<dyn Picker>>) -> Self {
        Self {
            feed: Feed::new(PERIOD.into()),
            api,
            picker,
            recent: Vec::new(),
            read_error: None,
            notices: Vec::new(),
            saved: Vec::new(),
            name: None,
        }
    }

    /// Asks through `picker` from now on, such as a test's answer.
    pub fn use_picker(&mut self, picker: Arc<dyn Picker>) {
        self.picker = Some(picker);
    }

    /// Why Save as… cannot run now, or `None` when it can.
    pub fn save_as_blocked(&self) -> Option<&'static str> {
        self.picker.is_none().then_some(NO_DIALOG)
    }

    /// Why the projects folder cannot be shown, or `None` when it can.
    pub fn folder_blocked(&self) -> Option<&'static str> {
        cfg!(target_arch = "wasm32").then_some("A browser page has no projects folder")
    }

    /// The recent projects as last read, newest first.
    pub fn recent(&self) -> &[RecentProjectOwned] {
        &self.recent
    }

    /// Why the recent projects could not be read, until the next read succeeds.
    pub fn read_error(&self) -> Option<&str> {
        self.read_error.as_deref()
    }

    /// The File, Recent submenu: the recent projects newest first, each marked saved or autosave.
    pub fn menu(&self) -> DynamicMenu {
        let gone = self.read_error.as_deref().map_or_else(
            || "No project is saved yet, and no autosaved untitled one is left".to_owned(),
            |error| format!("The recent projects could not be read: {error}"),
        );
        DynamicMenu::new(RECENT, "File/Recent")
            .order(12)
            .when_empty("No recent projects", gone)
            .entries(self.recent.iter().map(entry))
    }

    /// Takes the answers of finished reads and commands; never blocks. Call it once per frame.
    pub fn poll(&mut self, ctx: &egui::Context) {
        poll_reads(self, ctx);
    }

    /// The notices since the last call: a save, an open, or a failed command.
    pub fn take_notices(&mut self) -> Vec<Notice> {
        std::mem::take(&mut self.notices)
    }

    /// The sessions this window saved since the last call.
    pub fn take_saved(&mut self) -> Vec<SessionId> {
        std::mem::take(&mut self.saved)
    }

    /// Runs the action `id` of [actions]; returns whether it was one of them.
    pub fn fire(&mut self, id: &str) -> bool {
        match id {
            SAVE_AS => self.ask_save_as(),
            OPEN_FOLDER => self.send("session.open_projects_folder", model::show_folder, "Open projects folder"),
            _ => return false,
        }
        true
    }

    /// Runs the pick `key` of the menu `id`; returns whether it was one of [Self::menu].
    pub fn pick(&mut self, id: &str, key: &str) -> bool {
        let known = id == RECENT;
        if known {
            self.open(key);
        }
        known
    }

    /// Opens the recent project at `path` in a session of its own.
    pub fn open(&mut self, path: &str) {
        let path = path.to_owned();
        self.send("session.open", move |api| model::open(api, path.clone()), "Open the recent project");
    }

    /// Shows the window that asks for the name of a download while it is open, and downloads as answered. Call it once
    /// per frame, after the shell.
    pub fn dialog_ui(&mut self, ctx: &egui::Context) {
        let Some(answer) = self.name.as_mut().and_then(|name| name.ui(ctx)) else {
            return;
        };
        self.name = None;
        if let Some(file) = answer {
            self.send("session.project.save_as", move |api| model::save_to(api, file.clone()), "Save as");
        }
    }

    /// How a save reaches the person's files.
    fn saves(&self) -> Saves {
        self.picker.as_ref().map_or(Saves::Disk, |picker| picker.saves())
    }

    fn ask_save_as(&mut self) {
        let Some(picker) = self.picker.clone() else {
            return self.notice(Tone::Warn, NO_DIALOG.to_owned());
        };
        if matches!(self.saves(), Saves::Download(_)) {
            return self.send("session.project.suggest_path", model::suggest, "Save as");
        }
        self.send("session.project.save_as", move |api| model::save_as(api, Arc::clone(&picker)), "Save as");
    }

    /// Sends the command `name` that `command` makes, said in words as `what`.
    fn send<M, F>(&mut self, name: &'static str, command: M, what: &str)
    where
        M: FnMut(Caller) -> F + Send + 'static,
        F: Future<Output = Result<Done, Failed>> + Send + 'static,
    {
        send_or_notice(&mut self.feed, &self.api, name, command, what.to_owned(), &mut self.notices);
    }

    /// A notice that `what` happened when `result` is a failure.
    fn unless_done(&mut self, what: &str, result: Result<(), String>) {
        if let Err(error) = result {
            self.notice(Tone::Crit, format!("{what}: {error}"));
        }
    }

    /// Save as of session `of` ended with `result`: the file, `None` when the person closed the dialog.
    fn ended_save(&mut self, of: Option<SessionId>, result: Result<Option<PathBuf>, String>) {
        match result {
            Ok(Some(file)) => {
                self.saved.extend(of);
                self.notice(Tone::Good, self.saves().told(&file.to_string_lossy()));
            }
            Ok(None) => {}
            Err(error) => {
                let notice = Notice::new(Tone::Crit, format!("Save as failed: {error}"));
                self.notices.push(notice.of_save(of));
            }
        }
    }

    fn notice(&mut self, tone: Tone, text: String) {
        self.notices.push(Notice::new(tone, text));
    }
}

impl Reads for Projects {
    type Done = Done;
    const READ: &'static str = "session.recent";

    fn parts(&mut self) -> (&mut Feed<Done, Failed>, &mut Option<String>, &Api) {
        (&mut self.feed, &mut self.read_error, &self.api)
    }

    fn read(api: Caller) -> impl Future<Output = Result<Done, Failed>> + Send + 'static {
        model::read(api)
    }

    fn finish(&mut self, done: Result<Done, Failure<Failed>>) {
        let done = match done {
            Ok(done) => done,
            Err(failure) => return self.notice(Tone::Crit, format!("A command failed: {failure}")),
        };
        match done {
            Done::Read(list) => {
                self.read_error = None;
                self.recent = list;
            }
            Done::Suggested(file) => {
                if let Saves::Download(why) = self.saves() {
                    self.name = Some(NameAsk::new(&file, why));
                }
            }
            Done::Saved { of, result } => self.ended_save(of, result),
            Done::Opened { path, result } => self.unless_done(&format!("{path} was not opened"), result),
            Done::Shown(result) => self.unless_done("The projects folder was not shown", result),
        }
    }
}

/// The menu entry of `project`: its name, marked which kind it is, its place, size and age on hover.
fn entry(project: &RecentProjectOwned) -> DynamicEntry {
    let path = project.path.0.as_str();
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let (size, age) = (ve_basics::trim::bytes_text(project.bytes.get()), crate::recover::age_text(project.age));
    let (label, mark, what) = match project.kind {
        RecentKind::Saved => (name.trim_end_matches(".wwt").to_owned(), "saved", "Saved project"),
        RecentKind::Untitled | RecentKind::Unknown(_) => {
            (format!("untitled, {age} ago"), "autosave", "Autosaved untitled project, not saved under a name")
        }
    };
    let tooltip = format!("{what} {path}: {size}, written {age} ago. Click to open it in a session of its own");
    DynamicEntry::new(path, label).mark(mark).tooltip(tooltip)
}
