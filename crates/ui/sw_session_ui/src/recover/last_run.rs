//! How the last run ended, when nobody could read it then (PLAT-85): a bar item that stays until the person read it, whatever
//! the bar says meanwhile. A click opens what happened and the projects that were open, each with Open; Got it, or the last of
//! them opened from here, takes the item away.

use super::model::path_of;
use crate::notice::{Notice, Reads, poll_reads, send_or_notice};
use egui::Ui;
use std::collections::BTreeSet;
use std::future::Future;
use sw_api::Caller;
use sw_panels::{Api, Failed};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::Failure;
use ve_basics::fold_rest;
use ve_dash::Item;
use ve_theme::{ActionButton, Tip, Tone};
use ww_si::Secs;

/// The bar item that tells how the last run ended; its id on the bar.
pub const LAST_RUN: &str = "session.last_run";

/// How often the open projects are read again while the item shows, besides at once after an Open.
const PERIOD: Secs<u32> = Secs::new(2);

/// Most projects shown before the rest folds.
const SHOWN_MAX: usize = 4;

/// What the person is told until they read it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Told {
    /// The bar item's words.
    label: String,
    /// What happened.
    text: String,
    /// The paths of the projects that were open.
    projects: Vec<String>,
}

/// What a finished call gives.
#[derive(Debug)]
pub(crate) enum Done {
    /// The paths of the projects open now.
    Read(BTreeSet<String>),
    /// An open ended, or why it failed.
    Opened {
        /// The project's path.
        path: String,
        /// Why it failed.
        result: Result<(), String>,
    },
}

/// How the last run ended, until the person read it.
pub struct LastRun {
    api: Api,
    feed: Feed<Done, Failed>,
    told: Option<Told>,
    /// The paths of the projects open now.
    open: BTreeSet<String>,
    /// Those opened from here: an untitled one has no path among the open ones.
    opened: BTreeSet<String>,
    read_error: Option<String>,
    notices: Vec<Notice>,
}

impl LastRun {
    /// Nothing to tell yet; opens through `api`, the command API behind its gate.
    pub fn new(api: Api) -> Self {
        Self {
            feed: Feed::new(PERIOD.into()),
            api,
            told: None,
            open: BTreeSet::new(),
            opened: BTreeSet::new(),
            read_error: None,
            notices: Vec::new(),
        }
    }

    /// Tells `text` under the bar item `label` until it is read, and offers to open the `projects` that were open, by their
    /// paths.
    pub fn tell(&mut self, (label, text): (&str, &str), projects: Vec<String>) {
        self.opened.clear();
        self.told = Some(Told { label: label.to_owned(), text: text.to_owned(), projects });
    }

    /// Takes the answers of finished calls; never blocks. Call it once per frame, before the bar is built.
    pub fn poll(&mut self, ctx: &egui::Context) {
        if self.told.is_some() || self.is_busy() {
            poll_reads(self, ctx);
        }
    }

    /// The notices since the last call: an open that ended.
    pub fn take_notices(&mut self) -> Vec<Notice> {
        std::mem::take(&mut self.notices)
    }

    /// The bar item, until what it tells is read.
    pub fn item(&self) -> Option<Item> {
        let told = self.told.as_ref()?;
        let tooltip = "How the last run ended, and what was open: click to read it and to open that again.";
        Some(Item::popover(LAST_RUN, told.label.as_str()).hover(tooltip))
    }

    /// The popover's content: what happened, each project with Open, and Got it.
    pub fn ui(&mut self, ui: &mut Ui) {
        let Some(told) = self.told.clone() else { return };
        ui.label(told.text.as_str());
        if let Some(error) = &self.read_error {
            ve_theme::props::notice(ui, Tone::Warn, format!("Which projects are open now is not known: {error}"));
        }
        let (shown, rest) = told.projects.split_at(told.projects.len().min(SHOWN_MAX));
        for path in shown {
            self.row(ui, path);
        }
        if !rest.is_empty() {
            let header = format!("{} project{} below", rest.len(), if rest.len() == 1 { "" } else { "s" });
            fold_rest(ui, "session.last_run.rest", header, |ui| {
                for path in rest {
                    self.row(ui, path);
                }
            });
        }
        ui.horizontal(|ui| {
            if told.projects.len() > 1 {
                self.open_all(ui, &told.projects);
            }
            if ui.add(ActionButton::new("Got it", "Takes this off the bar; the messages keep it")).clicked() {
                self.told = None;
            }
        });
    }

    /// The button that opens all of `projects` not open yet.
    fn open_all(&mut self, ui: &mut Ui, projects: &[String]) {
        let left: Vec<&String> = projects.iter().filter(|path| !self.open.contains(*path)).collect();
        let why = left.is_empty().then_some("Each of them is open").or_else(|| self.busy());
        let button = ActionButton::new("Open all", "Opens each project in a tab of its own").disabled_because(why);
        if ui.add(button).clicked() {
            for path in left {
                self.send(path);
            }
        }
    }

    /// The project at `path`: its name and Open.
    fn row(&mut self, ui: &mut Ui, path: &str) {
        ui.horizontal(|ui| {
            let name = name_of(path);
            let shown = ui.label(name.as_str());
            Tip::new(name.as_str()).text(sw_panels::shown(path)).show(shown);
            let is_open = self.open.contains(path);
            let why = is_open.then_some("It is open").or_else(|| self.busy());
            let open = ActionButton::new("Open", "Opens this project again, in a tab of its own")
                .primary()
                .disabled_because(why);
            if ui.add(open).clicked() {
                self.send(path);
            }
        });
    }

    /// Why nothing can be opened now.
    fn busy(&self) -> Option<&'static str> {
        self.is_busy().then_some("A project still opens")
    }

    fn is_busy(&self) -> bool {
        self.feed.commands_waiting() > 0
    }

    /// Opens the project at `path`.
    fn send(&mut self, path: &str) {
        let (what, path) = (format!("Open {}", name_of(path)), path.to_owned());
        let call = move |api| open(api, path.clone());
        send_or_notice(&mut self.feed, &self.api, "session.open", call, what, &mut self.notices);
    }

    /// Takes the end of the open of `path`: with the last of the projects open, the item was read.
    fn ended(&mut self, path: String, result: Result<(), String>) {
        let name = name_of(&path);
        if let Err(error) = result {
            return self.notices.push(Notice::new(Tone::Crit, format!("{name} was not opened: {error}")));
        }
        self.notices.push(Notice::new(Tone::Good, format!("Opened the project {name}")));
        self.opened.insert(path);
        let is_open = |path: &String| self.open.contains(path) || self.opened.contains(path);
        if self.told.as_ref().is_some_and(|told| told.projects.iter().all(is_open)) {
            self.told = None;
        }
    }
}

impl Reads for LastRun {
    type Done = Done;
    const READ: &'static str = "session.list";

    fn parts(&mut self) -> (&mut Feed<Done, Failed>, &mut Option<String>, &Api) {
        (&mut self.feed, &mut self.read_error, &self.api)
    }

    fn read(api: Caller) -> impl Future<Output = Result<Done, Failed>> + Send + 'static {
        read(api)
    }

    fn finish(&mut self, done: Result<Done, Failure<Failed>>) {
        match done {
            Ok(Done::Read(open)) => {
                self.read_error = None;
                self.open = open;
            }
            Ok(Done::Opened { path, result }) => self.ended(path, result),
            Err(failure) => self.notices.push(Notice::new(Tone::Crit, format!("A command failed: {failure}"))),
        }
    }
}

/// The name of the project file at `path`, on one line.
fn name_of(path: &str) -> String {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    sw_panels::shown_name(name.trim_end_matches(".wwt"))
}

/// Reads which projects are open.
fn read(api: Caller) -> impl Future<Output = Result<Done, Failed>> + Send + 'static {
    async move {
        let cx = api.cx();
        let list = api.session().list(&cx).await?;
        let paths = list.iter().filter_map(|session| session.path.as_ref());
        Ok(Done::Read(paths.map(|path| path.0.as_str().to_owned()).collect()))
    }
}

/// Opens the project at `path` in a session of its own.
fn open(api: Caller, path: String) -> impl Future<Output = Result<Done, Failed>> + Send + 'static {
    async move {
        let cx = api.cx();
        let result = match path_of(&path) {
            Ok(named) => api.session().open(&cx, named).await.map(drop).map_err(|e| e.to_string()),
            Err(error) => Err(error),
        };
        Ok(Done::Opened { path, result })
    }
}

#[cfg(test)]
mod tests {
    use super::name_of;

    #[test]
    fn a_project_is_named_by_its_file() {
        assert_eq!(name_of("/home/ann/boards/pump.wwt"), "pump");
        assert_eq!(name_of("C:\\boards\\pump.wwt"), "pump");
    }
}
