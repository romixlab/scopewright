//! The Agents panel (AI-3): the agents and tools connected to the session, the calls they wait on, the grants in
//! force, the policy, and the one button that stops them all.
//!
//! Every action is a command of the actors area, sent through the gate as the person at the window, the same way
//! an agent's calls go; the panel never changes the domain itself. It draws nothing over the work: a call that
//! waits blinks its card here, and the app's shell follows the waiting calls with [Waiting] for its notices and
//! the count on the Agents tab. [AgentsWidget] puts the panel in the app's tiles.
//!
//! The panel reads the area when the session's change feed tells of a change in it, and when a call or a grant runs
//! out (AI-13).

mod actors;
mod approvals;
mod grants;
mod model;
mod policy;
mod text;
mod waiting;
mod widget;

use egui::{Context, ScrollArea, Ui};
use model::{Command, Done, Shown};
use std::time::Duration;
use sw_api::sw_api_types::ApprovalStateOwned;
use sw_panels::Changes;
use ve_basics::calls::Feed;
use ve_theme::Tone;
use ve_theme::loading::SkeletonRows;
use ww_si::Millis;

pub use model::Now;
pub use sw_panels::Api;
pub use waiting::Waiting;
pub use widget::{AGENTS_INFO, AgentsWidget, is_agents};

/// The panel's title, also its tab's name.
pub const AGENTS_TITLE: &str = "Agents";

/// Placeholder rows while the first read of the actors runs.
const READING_ROWS: usize = 3;

/// How long after a failed read the panel reads again.
const RETRY: Millis<u32> = Millis::new(1_000);

/// How often the time left of a call or a grant is drawn anew.
const COUNTDOWN: Millis<u32> = Millis::new(1_000);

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
    feed: Feed<Done, Changes>,
    shown: Option<Shown>,
    read_error: Option<String>,
    /// What the last command that failed came to, shown until the next one succeeds.
    failed: Option<String>,
    reasons: approvals::Reasons,
    policy: policy::Editor,
}

impl AgentsPanel {
    /// A panel over `api`, the command API behind its gate, counting time left by the session clock `now`.
    pub fn new(api: Api, now: Now) -> Self {
        Self {
            feed: sw_panels::following(api.clone(), model::shows),
            api,
            now,
            shown: None,
            read_error: None,
            failed: None,
            reasons: approvals::Reasons::default(),
            policy: policy::Editor::default(),
        }
    }

    /// Calls waiting for an answer, as last read.
    pub fn waiting(&self) -> usize {
        self.shown.as_ref().map_or(0, |s| s.approvals.iter().filter(|a| is_pending(&a.state)).count())
    }

    /// A frame of the panel: reads when something changed, takes the answers of finished commands, and draws; never blocks.
    pub fn ui(&mut self, ui: &mut Ui) {
        let api = &self.api;
        for done in self.feed.poll(ui.ctx(), || model::read(api.clone())) {
            self.finish(ui.ctx(), done);
        }
        let mut asks = Vec::new();
        let Self { now, feed, shown, read_error, failed, reasons, policy, .. } = self;
        asks.extend(actors::stop_all(ui, shown.as_ref()));
        if let Some(failed) = failed {
            ve_theme::props::notice(ui, Tone::Crit, failed.as_str());
        }
        if let Some(error) = read_error {
            ve_theme::props::notice(ui, Tone::Crit, format!("The actors could not be read: {error}"));
        }
        if let Some(why) = feed.trigger().refused() {
            let text = format!("The session's changes are not followed, so this list may be a second old: {why}");
            ve_theme::props::notice(ui, Tone::Warn, text);
        }
        let Some(shown) = shown else {
            ui.add(SkeletonRows::new(READING_ROWS).waiting_for("The connected agents, their calls and grants"));
            return;
        };
        let at = now();
        if shown.next_end().is_some() {
            ui.ctx().request_repaint_after(COUNTDOWN.into());
        }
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

    fn send(&mut self, ask: Ask) {
        let Ask { command, what } = ask;
        if self.feed.send(model::send(self.api.clone(), command, what.clone())).is_err() {
            self.failed = Some(format!("{what} was not sent: too many commands wait"));
        }
    }

    fn finish(&mut self, ctx: &Context, done: Done) {
        match done {
            Done::Read(Ok(shown)) => {
                self.read_error = None;
                self.reasons.keep(&shown.approvals);
                self.policy.follow(&shown.policy);
                if let Some(end) = shown.next_end() {
                    self.feed.read_within(ctx, text::wait((self.now)(), end).into());
                }
                self.shown = Some(shown);
            }
            Done::Read(Err(error)) => {
                self.read_error = Some(error);
                self.feed.read_within(ctx, RETRY.into());
            }
            Done::Sent { what, result } => {
                self.failed = result.err().map(|error| format!("{what} failed: {error}"));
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
