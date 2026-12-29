//! The spilled untitled projects left in the untitled folder by an earlier quit or crash, offered back at start
//! (PLAT-20): a bar item names how many, a click opens the bar's own small content listing each with Open and
//! Discard; no pop-up over the work. `session.untitled` is read once at start and again after any Open or Discard,
//! of this bar's own or elsewhere; `session.open` and `session.discard_untitled` are the commands sent.

mod last_run;
mod model;

pub use last_run::{LAST_RUN, LastRun};

use crate::notice::{Notice, Reads, What, poll_reads, send_command};
use egui::Ui;
use model::{Command, Done};
use std::future::Future;
use sw_api::Caller;
use sw_api::sw_session_api::UntitledInfoOwned;
use sw_panels::{Api, Failed};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::Failure;
use ve_basics::fold_rest;
use ve_basics::trim::bytes_text;
use ve_dash::Item;
use ve_theme::{ActionButton, Tip, Tone};
use ww_si::prefix::One;
use ww_si::units::{Day, Hour};
use ww_si::{Days, Hours, Rounding, Secs};

/// The bar item offering the spilled untitled projects back; its id on the bar.
pub const UNTITLED: &str = "session.untitled";

/// How often the bar reads the list again, besides at once after an Open or a Discard.
const PERIOD: Secs<u32> = Secs::new(10);

/// Most entries shown before the rest folds (BAS-5).
const SHOWN_MAX: usize = 3;

/// The spilled untitled projects left to recover: read at start and again after Open or Discard.
pub struct Recoverer {
    api: Api,
    feed: Feed<Done, Failed>,
    list: Vec<UntitledInfoOwned>,
    read_error: Option<String>,
    notices: Vec<Notice>,
}

impl Recoverer {
    /// The recovery bar over `api`, the command API behind its gate.
    pub fn new(api: Api) -> Self {
        Self {
            feed: Feed::new(PERIOD.into()),
            api,
            list: Vec::new(),
            read_error: None,
            notices: Vec::new(),
        }
    }

    /// Takes the answers of finished reads and commands; never blocks. Call it once per frame, before the bar is
    /// built.
    pub fn poll(&mut self, ctx: &egui::Context) {
        poll_reads(self, ctx);
    }

    /// The notices since the last call: an open, a discard, or a failed command.
    pub fn take_notices(&mut self) -> Vec<Notice> {
        std::mem::take(&mut self.notices)
    }

    /// The bar item offering the projects back, once there is at least one.
    pub fn item(&self) -> Option<Item> {
        if self.list.is_empty() {
            return None;
        }
        let label = match self.list.len() {
            1 => "1 untitled session".to_owned(),
            n => format!("{n} untitled sessions"),
        };
        let tooltip = "Left in the untitled folder by an earlier quit or crash: click to open one back or discard it.";
        Some(Item::popover(UNTITLED, label).hover(tooltip))
    }

    /// The popover's content: each project with Open and Discard.
    pub fn ui(&mut self, ui: &mut Ui) {
        if let Some(error) = &self.read_error {
            ve_theme::props::notice(ui, Tone::Crit, format!("The untitled projects could not be read: {error}"));
        }
        if self.list.is_empty() {
            ui.weak("Nothing left to recover.");
            return;
        }
        let busy = self.feed.commands_waiting() > 0;
        let list = self.list.clone();
        let at = list.len().min(SHOWN_MAX);
        let (shown, rest) = list.split_at(at);
        for found in shown {
            self.row(ui, found, busy);
        }
        if !rest.is_empty() {
            let header = format!("{} untitled session{} below", rest.len(), if rest.len() == 1 { "" } else { "s" });
            fold_rest(ui, "session.untitled.rest", header, |ui| {
                for found in rest {
                    self.row(ui, found, busy);
                }
            });
        }
    }

    /// One project: its name, size and age, Open and Discard.
    fn row(&mut self, ui: &mut Ui, found: &UntitledInfoOwned, busy: bool) {
        let path = found.path.0.as_str().to_owned();
        let name = sw_panels::shown_name(path.rsplit(['/', '\\']).next().unwrap_or(path.as_str()));
        let size = bytes_text(found.bytes.get());
        let age = age_text(found.age);
        ui.horizontal(|ui| {
            let shown = ui.label(format!("{name} · {size} · {age} old"));
            Tip::new(name.as_str()).text(sw_panels::shown(&path)).show(shown);
            let why = busy.then(|| "A command of the session still runs".to_owned());
            let open = ActionButton::new("Open", "Open this session back, as it was")
                .primary()
                .disabled_because(why.clone());
            if ui.add(open).clicked() {
                self.send(Command::Open(path.clone()));
            }
            let discard = ActionButton::new("Discard", "Remove it from the untitled folder without opening it")
                .danger()
                .disabled_because(why);
            if ui.add(discard).clicked() {
                self.send(Command::Discard(path));
            }
        });
    }

    fn send(&mut self, command: Command) {
        send_command((&mut self.feed, &mut self.notices), &self.api, "session.untitled.send", command, model::send);
    }

    fn notice(&mut self, tone: Tone, text: String) {
        self.notices.push(Notice::new(tone, text));
    }
}

impl Reads for Recoverer {
    type Done = Done;
    const READ: &'static str = "session.untitled";

    fn parts(&mut self) -> (&mut Feed<Done, Failed>, &mut Option<String>, &Api) {
        (&mut self.feed, &mut self.read_error, &self.api)
    }

    fn read(api: Caller) -> impl Future<Output = Result<Done, Failed>> + Send + 'static {
        model::read(api)
    }

    fn finish(&mut self, done: Result<Done, Failure<Failed>>) {
        match done {
            Ok(Done::Read(list)) => {
                self.read_error = None;
                self.list = list;
            }
            Ok(Done::Sent { command, result }) => match result {
                Ok(()) => self.notice(Tone::Good, format!("{} done", command.what())),
                Err(error) => self.notice(Tone::Crit, format!("{} failed: {error}", command.what())),
            },
            Err(failure) => self.notice(Tone::Crit, format!("A command failed: {failure}")),
        }
    }
}

/// How long ago, in words: "2 days", "1 hour", "less than an hour".
pub(crate) fn age_text(age: Secs<u32>) -> String {
    let one_day = Days::<u32>::new(1);
    if let Some(days) = age.convert_rounded::<Day, One, u32>(Rounding::Truncate) {
        if days >= one_day {
            return format!("{} day{}", days.get(), if days == one_day { "" } else { "s" });
        }
    }
    let one_hour = Hours::<u32>::new(1);
    if let Some(hours) = age.convert_rounded::<Hour, One, u32>(Rounding::Truncate) {
        if hours >= one_hour {
            // spirit-level: allow(unit-in-text) the word is the unit of `hours` itself, singular or plural by its own value
            return format!("{} hour{}", hours.get(), if hours == one_hour { "" } else { "s" });
        }
    }
    "less than an hour".to_owned()
}
