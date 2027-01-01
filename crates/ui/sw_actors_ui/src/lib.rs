//! The Agents panel (AI-3): the agents and tools connected to the session, the calls they wait on, the grants in
//! force, the policy, and the one button that stops them all.
//!
//! Every action is a command of the actors area, sent through the gate as the person at the window, the same way
//! an agent's calls go; the panel never changes the domain itself. It draws nothing over the work: a call that
//! waits blinks its card here, and the app's shell follows the waiting calls with [Waiting] for its messages and
//! their count on the bottom bar. The app draws the panel in its Agents window; [AgentsWidget] puts it in the tiles.
//!
//! The panel reads the area when the session's change feed tells of a change in it, and when a call or a grant runs
//! out (AI-13).

mod actors;
mod always;
mod approvals;
mod far_texts;
mod grants;
mod model;
mod policy;
mod text;
mod waiting;
mod widget;

use egui::{Context, ScrollArea, Ui, Vec2};
use model::{Command, Done, Shown};
use sw_api::sw_api_types::{AnswerOwned, ApprovalId, ApprovalStateOwned};
use sw_panels::{Changes, Failed};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::{Failure, Spec};
use ve_theme::Tone;
use ve_theme::loading::SkeletonRows;
use ww_si::Millis;

pub use always::AlwaysPanel;
pub use far_texts::FarTextsPanel;
pub use model::Now;
pub use sw_panels::Api;
pub use waiting::Waiting;
pub use widget::{AGENTS_INFO, AgentsWidget, is_agents};

/// The panel's title, also its tool's name.
pub const AGENTS_TITLE: &str = "Agents";

/// Placeholder rows while the first read of the actors runs.
const READING_ROWS: usize = 3;

/// The width of the panel fitted to its content until the policy's rules are measured, points.
const FITTED_WIDTH_DEFAULT: f32 = 440.0;

/// How long after a failed read the panel reads again.
const RETRY: Millis<u32> = Millis::new(1_000);

/// How often the time left of a call or a grant is drawn anew.
const COUNTDOWN: Millis<u32> = Millis::new(1_000);

/// What the app says of a call that asks the person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum News {
    /// The call `call` started to wait.
    Waits {
        /// Its approval.
        call: ApprovalId,
        /// Who waits, and for what, in words.
        text: String,
    },
    /// The call `call`, told of before, waits no more.
    Ended {
        /// Its approval.
        call: ApprovalId,
        /// Whose call it was, and how it ended, in words.
        text: String,
    },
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
    feed: Feed<Done, Failed, Changes>,
    shown: Option<Shown>,
    read_error: Option<String>,
    /// What the last command that failed came to, shown until the next one succeeds.
    failed: Option<String>,
    /// What the last stop leaves, shown until the next command.
    left: Option<String>,
    reasons: approvals::Reasons,
    policy: policy::Editor,
    /// The waiting call to scroll to, until its card is in view.
    sought: Option<ApprovalId>,
    /// The size [`Self::fitted_ui`] last drew at.
    fitted: Vec2,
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
            left: None,
            reasons: approvals::Reasons::default(),
            policy: policy::Editor::default(),
            sought: None,
            fitted: Vec2::ZERO,
        }
    }

    /// Calls waiting for an answer, as last read.
    pub fn waiting(&self) -> usize {
        self.shown.as_ref().map_or(0, |s| s.approvals.iter().filter(|a| is_pending(&a.state)).count())
    }

    /// Scrolls to the card of the waiting call `call`, once the panel read it.
    pub fn seek(&mut self, call: ApprovalId) {
        self.sought = Some(call);
    }

    /// A frame of the panel filling `ui`: reads when something changed, takes the answers of finished commands, and
    /// draws; never blocks.
    pub fn ui(&mut self, ui: &mut Ui) {
        self.draw(ui, ScrollArea::vertical().auto_shrink(false));
    }

    /// [`Self::ui`] as large as its content, for a window that follows it: as wide as the policy's rules, as high as
    /// the sections. Past `max` it scrolls.
    pub fn fitted_ui(&mut self, ui: &mut Ui, max: Vec2) {
        let bar = ui.spacing().scroll.allocated_width();
        let width = |panel: &Self| panel.policy.rules_width.map_or(FITTED_WIDTH_DEFAULT, |rules| rules + bar).min(max.x);
        let drawn = width(self);
        ui.set_width(drawn);
        ui.set_max_height(max.y);
        self.draw(ui, ScrollArea::vertical().auto_shrink([false, true]));
        let size = Vec2::new(width(self), ui.min_size().y);
        if (size - self.fitted).abs().max_elem() > 0.5 {
            self.fitted = size;
            // the window takes the new size a pass later: this one would show it cut
            ui.ctx().request_discard("the Agents panel changed its size");
        }
    }

    /// The panel's frame, its sections in `scroll`.
    fn draw(&mut self, ui: &mut Ui, scroll: ScrollArea) {
        let api = &self.api;
        for done in self.feed.poll(ui.ctx(), || sw_panels::run(api, Spec::read("actors.read"), model::read)) {
            self.finish(ui.ctx(), done);
        }
        if let Some(error) = sw_panels::failed_read(&mut self.feed, ui.ctx(), RETRY) {
            self.read_error = Some(error);
        }
        let mut asks = Vec::new();
        let Self {
            now,
            feed,
            shown,
            read_error,
            failed,
            left,
            reasons,
            policy,
            sought,
            ..
        } = self;
        asks.extend(actors::stop_all(ui, shown.as_ref()));
        if let Some(failed) = failed {
            ve_theme::props::notice(ui, Tone::Crit, failed.as_str());
        }
        if let Some(left) = left {
            ve_theme::props::notice(ui, Tone::Warn, left.as_str());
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
        scroll.show(ui, |ui| {
            approvals::waiting(ui, shown, at, (reasons, sought), &mut asks);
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
        let api = &self.api;
        let named = what.clone();
        let send = move |api| model::send(api, command.clone(), named.clone());
        if self.feed.send(|| sw_panels::run(api, Spec::command("actors.send"), send)).is_err() {
            self.failed = Some(format!("{what} was not sent: too many commands wait"));
        }
    }

    fn finish(&mut self, ctx: &Context, done: Result<Done, Failure<Failed>>) {
        match done {
            Ok(Done::Read(shown)) => {
                self.read_error = None;
                self.reasons.keep(&shown.approvals);
                self.policy.follow(&shown.policy);
                if let Some(end) = shown.next_end() {
                    self.feed.read_within(ctx, text::wait((self.now)(), end).into());
                }
                self.shown = Some(shown);
            }
            Ok(Done::Sent { what, result, kept }) => {
                self.left = (kept > 0).then(|| text::still_kept(kept));
                self.failed = result.err().map(|error| format!("{what} failed: {error}"));
            }
            Err(failure) => self.failed = Some(format!("A command failed: {failure}")),
        }
    }
}

/// Answers the approval `id` through the gate, as the person, for another panel that shows a call that waits (AI-29).
///
/// # Errors
///
/// Why the answer was not taken, in words: the call expired, or another window answered it.
pub async fn answer(api: sw_api::Caller, id: ApprovalId, answer: AnswerOwned) -> Result<Result<(), String>, Failed> {
    match model::send(api, Command::Answer(id, answer), String::new()).await? {
        Done::Sent { result, .. } => Ok(result),
        Done::Read(_) => Ok(Ok(())),
    }
}

/// Whether an approval still waits for a person.
pub(crate) fn is_pending(state: &ApprovalStateOwned) -> bool {
    matches!(state, ApprovalStateOwned::Pending)
}
