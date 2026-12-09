//! The Agents panel (AI-3): the agents and tools connected to the session, the calls they wait on, the grants in
//! force, the policy, and the one button that stops them all.
//!
//! Every action is a command of the actors area, sent through the gate as the person at the window, the same way
//! an agent's calls go; the panel never changes the domain itself. It draws nothing over the work: a call that
//! waits blinks its card here, and the app's shell follows the waiting calls with [Waiting] for its notices and
//! the count on the Agents tab. [AgentsWidget] puts the panel in the app's tiles.

mod actors;
mod approvals;
mod calls;
mod grants;
mod model;
mod policy;
mod text;
mod waiting;
mod widget;

use calls::Calls;
use egui::{Context, ScrollArea, Ui};
use model::{Command, Done, Shown};
use std::time::Duration;
use sw_api::sw_api_types::ApprovalStateOwned;
use ve_theme::{Tone, UiExt as _};
use ww_si::Millis;

pub use model::{Api, Now};
pub use waiting::Waiting;
pub use widget::{AGENTS_INFO, AgentsWidget, is_agents};

/// The panel's title, also its tab's name.
pub const AGENTS_TITLE: &str = "Agents";

/// How often the panel reads the actors area again.
// TODO(AI-13): follow the session's change feed instead of reading on a timer.
const REFRESH: Millis<u32> = Millis::new(500);

/// Half a blink of a waiting call's card.
pub(crate) const BLINK: Millis<u32> = Millis::new(600);

/// A short notice for the app to show: a call that started to wait.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    /// How it reads: [Tone::Warn] for a call that waits.
    pub tone: Tone,
    /// The text.
    pub text: String,
}

/// A command the panel's views ask for, with its words for the notice.
pub(crate) struct Ask {
    /// The command.
    pub(crate) command: Command,
    /// The command in words: "Stop claude-code#1".
    pub(crate) what: String,
}

/// The Agents panel.
pub struct AgentsPanel {
    api: Api,
    now: Now,
    calls: Calls<Done>,
    shown: Option<Shown>,
    read_error: Option<String>,
    reading: bool,
    read_due: Option<Duration>,
    /// What the last command that failed came to, shown until the next one succeeds.
    failed: Option<String>,
    reasons: approvals::Reasons,
    policy: policy::Editor,
}

impl AgentsPanel {
    /// A panel over `api`, the command API behind its gate, counting time left by the session clock `now`.
    pub fn new(api: Api, now: Now) -> Self {
        Self {
            api,
            now,
            calls: Calls::default(),
            shown: None,
            read_error: None,
            reading: false,
            read_due: None,
            failed: None,
            reasons: approvals::Reasons::default(),
            policy: policy::Editor::default(),
        }
    }

    /// Calls waiting for an answer, as last read.
    pub fn waiting(&self) -> usize {
        self.shown.as_ref().map_or(0, |s| s.approvals.iter().filter(|a| is_pending(&a.state)).count())
    }

    /// Reads the actors area when due and takes the answers of finished commands; never blocks. [Self::ui] calls
    /// it every frame.
    pub fn poll(&mut self, ctx: &Context) {
        let now = Duration::from_secs_f64(ctx.input(|i| i.time).max(0.0));
        if !self.reading && self.read_due.is_none_or(|due| now >= due) {
            self.read();
            self.read_due = Some(now + Duration::from(REFRESH));
        }
        for done in self.calls.poll(ctx) {
            self.finish(done);
        }
        if let Some(due) = self.read_due {
            ctx.request_repaint_after(due.saturating_sub(now));
        }
    }

    /// Draws the panel.
    pub fn ui(&mut self, ui: &mut Ui) {
        self.poll(ui.ctx());
        let mut asks = Vec::new();
        let Self { now, shown, read_error, failed, reasons, policy, .. } = self;
        asks.extend(actors::stop_all(ui, shown.as_ref()));
        if let Some(failed) = failed {
            ve_theme::props::notice(ui, Tone::Crit, failed.as_str());
        }
        if let Some(error) = read_error {
            ve_theme::props::notice(ui, Tone::Crit, format!("The actors could not be read: {error}"));
        }
        let Some(shown) = shown else {
            ui.muted_label("Reading the connected agents…");
            return;
        };
        let at = now();
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            approvals::waiting(ui, shown, at, reasons, &mut asks);
            actors::connected(ui, shown, &mut asks);
            grants::list(ui, shown, at, &mut asks);
            policy.ui(ui, shown, &mut asks);
            approvals::answered(ui, shown);
        });
        for ask in asks {
            self.send(ask);
        }
    }

    fn read(&mut self) {
        match self.calls.start(model::read(self.api.clone())) {
            Ok(()) => self.reading = true,
            Err(calls::Full) => self.failed = Some("The agents were not read: too many commands wait".to_owned()),
        }
    }

    fn send(&mut self, ask: Ask) {
        let Ask { command, what } = ask;
        if self.calls.start(model::send(self.api.clone(), command, what.clone())).is_err() {
            self.failed = Some(format!("{what} was not sent: too many commands wait"));
        }
    }

    fn finish(&mut self, done: Done) {
        match done {
            Done::Read(Ok(shown)) => {
                self.reading = false;
                self.read_error = None;
                self.reasons.keep(&shown.approvals);
                self.policy.follow(&shown.policy);
                self.shown = Some(shown);
            }
            Done::Read(Err(error)) => {
                self.reading = false;
                self.read_error = Some(error);
            }
            Done::Sent { what, result } => {
                self.failed = result.err().map(|error| format!("{what} failed: {error}"));
                self.read_due = None;
            }
        }
    }
}

/// Whether an approval still waits for a person.
pub(crate) fn is_pending(state: &ApprovalStateOwned) -> bool {
    matches!(state, ApprovalStateOwned::Pending)
}

/// Whether a waiting call's card shows its warning border now: it blinks, and stays on under reduced motion.
pub(crate) fn blink(ui: &Ui) -> bool {
    if ve_theme::motion::reduced(ui) {
        return true;
    }
    let half = Duration::from(BLINK);
    let now = Duration::from_secs_f64(ui.input(|i| i.time).max(0.0));
    ui.ctx().request_repaint_after(half);
    (now.as_millis() / half.as_millis()).is_multiple_of(2)
}
