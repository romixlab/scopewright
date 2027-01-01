//! The panel of one window: it reads the links when they changed, sends what the person clicked, and draws.

use crate::ask::JoinAsk;
use crate::model::{self, Act, Done};
use crate::new_link::NewLink;
use crate::words::{self, Summary};
use crate::{joins, shares};
use egui::{Context, Ui};
use sw_commands::Commands;
use sw_panels::{Api, Started};
use sw_settings::ShareSettings;
use sw_share_api::{JoinId, JoinStateOwned, LinkTextOwned, ShareStateOwned};
use ve_basics::calls::im_promise::Failure;
use ve_theme::Tone;
use ve_theme::loading::SkeletonRows;
use ve_theme::props::notice;
use ww_api::prelude::MaxLen;
use ww_si::Millis;

/// How often the times and the amounts are read again while the panel shows a link.
const READ_EVERY: Millis<u64> = Millis::new(1_000);
/// Placeholder rows while the first read runs.
const READING_ROWS: usize = 3;

/// The Share panel of one window.
pub struct SharePanel {
    commands: Commands,
    api: Api,
    state: Option<ShareStateOwned>,
    /// Which state of the links was read last, and when.
    read: Option<(u64, Millis<u64>)>,
    reads: Started<Done>,
    acts: Started<Done>,
    /// What the last command came to.
    last: Option<Result<String, String>>,
    new_link: NewLink,
    ask: Option<JoinAsk>,
    /// The name the person gave last.
    name: String,
    /// The links this window opened that show their project as soon as the owner says yes.
    shows: Vec<JoinId>,
    /// The panel was drawn since the last read.
    is_seen: bool,
}

impl SharePanel {
    /// The panel of the window of `commands`, which calls on `api`.
    pub fn new(commands: &Commands, api: Api) -> Self {
        Self {
            commands: commands.clone(),
            api,
            state: None,
            read: None,
            reads: Started::with_max(1),
            acts: Started::new(),
            last: None,
            new_link: NewLink::default(),
            ask: None,
            name: String::new(),
            shows: Vec::new(),
            is_seen: false,
        }
    }

    /// Takes the answers and reads the links again when they changed; never waits. Call it once a frame, the panel shown or
    /// not: the bottom bar tells of a guest who asks.
    pub fn poll(&mut self, ctx: &Context) {
        for done in self.reads.poll().into_iter().chain(self.acts.poll()) {
            self.take(ctx, done);
        }
        let (revision, now) = (self.commands.shares_revision(), sw_panels::window_time(ctx));
        let is_due = match self.read {
            // a session without a sharer has no links: the panel asks why only when it is looked at
            None => revision != 0 || self.is_seen,
            Some((read, at)) => {
                let is_old = self.is_seen && self.has_links() && now >= at.saturating_add(READ_EVERY);
                read != revision || is_old
            }
        };
        if is_due && self.reads.is_empty() && self.reads.start(|| sw_panels::spawn(&self.api, "share.list", model::read)).is_ok() {
            self.read = Some((revision, now));
            self.is_seen = false;
        }
    }

    /// Whether any link of this PC or of another one is listed.
    fn has_links(&self) -> bool {
        self.state.as_ref().is_some_and(|state| !state.shares.is_empty() || !state.joins.is_empty())
    }

    fn take(&mut self, ctx: &Context, done: Result<Done, Failure<sw_panels::Failed>>) {
        match done {
            Ok(Done::Read(state)) => {
                self.state = Some(state);
                self.show_ready();
            }
            Ok(Done::Did(what)) => self.last = Some(Ok(what)),
            Ok(Done::Link(link)) => {
                ctx.copy_text(link.0.to_string());
                self.last = Some(Ok("The link is on the clipboard".to_owned()));
            }
            Ok(Done::Joined(join)) => {
                self.shows.push(join);
                self.last = Some(Ok("The other PC is asked".to_owned()));
            }
            Err(why) => self.last = Some(Err(why.to_string())),
        }
        ctx.request_repaint();
    }

    /// Opens the projects whose owners said yes since this window asked them.
    fn show_ready(&mut self) {
        let Some(state) = &self.state else { return };
        let ready = |id: &JoinId| state.joins.iter().any(|join| join.id == *id && matches!(join.state, JoinStateOwned::Ready));
        let (now, later): (Vec<_>, Vec<_>) = core::mem::take(&mut self.shows).into_iter().partition(ready);
        self.shows = later;
        self.shows.retain(|id| state.joins.iter().any(|join| join.id == *id));
        for join in now {
            self.send(Act::Show(join));
        }
    }

    fn send(&mut self, act: Act) {
        let run = |api| model::run(api, act);
        if let Err(full) = self.acts.start(|| sw_panels::spawn(&self.api, "share.act", run)) {
            self.last = Some(Err(format!("Nothing was done: {full}")));
        }
    }

    /// Asks the person whether the shared project behind the link `text` is opened; says so where it is none.
    pub fn ask_to_join(&mut self, text: &str) {
        match MaxLen::new(text.trim().to_owned()) {
            Ok(link) => {
                self.ask = Some(JoinAsk::new(LinkTextOwned(link), self.name.clone()));
            }
            Err(_) => self.last = Some(Err("The link was not opened: it is longer than any link of Scopewright".to_owned())),
        }
    }

    /// Draws the question about a link of another PC, while there is one.
    pub fn dialog_ui(&mut self, ctx: &Context) {
        let Some(answer) = self.ask.as_mut().and_then(|ask| ask.ui(ctx)) else {
            return;
        };
        self.ask = None;
        if let Some(act) = answer {
            if let Act::Join(_, name) = &act {
                self.name = name.to_string();
            }
            self.send(act);
        }
        ctx.request_repaint();
    }

    /// What the bottom bar says; `None` while no link of this PC lives.
    pub fn summary(&self) -> Option<Summary> {
        self.state.as_ref().and_then(words::summary)
    }

    /// Draws the panel. `settings` are how links are made; `None` while their section is held.
    pub fn ui(&mut self, ui: &mut Ui, settings: Option<&ShareSettings>) {
        self.is_seen = true;
        if self.has_links() {
            ui.ctx().request_repaint_after(core::time::Duration::from_millis(READ_EVERY.get()));
        }
        let mut acts = Vec::new();
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let Some(state) = &self.state else {
                ui.ctx().request_repaint();
                ui.add(SkeletonRows::new(READING_ROWS).waiting_for("The links and their guests"));
                return;
            };
            if let Some(why) = &state.unavailable {
                notice(ui, Tone::Warn, sw_panels::shown(why));
            }
            sw_panels::outcome(ui, self.last.as_ref());
            let settings = settings.filter(|_| state.unavailable.is_none());
            acts.extend(self.new_link.ui(ui, &self.commands, settings));
            shares::ui(ui, &state.shares, &mut acts);
            joins::ui(ui, &state.joins, &mut acts);
        });
        for act in acts {
            self.send(act);
        }
    }
}
