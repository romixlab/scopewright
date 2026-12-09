//! The calls waiting for the person, watched for the app's shell: the count on the Agents tab, its blink, and a
//! notice for each call that starts to wait.
//!
//! Cheap enough for every frame: it reads the actors' waiting generation, an atomic, and lists the approvals only
//! when that moved. The actors wake the window when a call starts or stops waiting, also while it is idle.

use crate::model::Now;
use crate::{AGENTS_TITLE, Notice};
use egui::Ui;
use std::sync::Arc;
use std::task::Waker;
use std::time::Duration;
use sw_actors::Actors;
use sw_api::sw_actors_api::ApprovalFilter;
use sw_api::sw_api_types::{ApprovalId, ApprovalOwned};
use ve_theme::{Tone, UiExt as _};
use ww_si::Millis;

/// How long the tab's count blinks after a call starts to wait.
const RAIL_BLINK: Millis<u32> = Millis::new(8_000);

/// A call that waits, with its actor's name.
struct Held {
    approval: ApprovalOwned,
    who: String,
}

/// The calls waiting for the person, as the shell shows them.
pub struct Waiting {
    actors: Arc<Actors>,
    now: Now,
    seen: Option<u64>,
    pending: Vec<Held>,
    /// When the newest call started to wait, on the window's clock (egui's input time, in seconds).
    arrived: Option<f64>,
}

impl Waiting {
    /// Watches the calls held by `actors`, counting time by the session clock `now`; repaints the window of `ctx`
    /// when a call starts or stops waiting.
    pub fn new(actors: Arc<Actors>, now: Now, ctx: &egui::Context) -> Self {
        actors.wake_on_waiting(Waker::from(Arc::new(crate::calls::Repaint(ctx.clone()))));
        Self { actors, now, seen: None, pending: Vec::new(), arrived: None }
    }

    /// Takes in what changed since the last frame; the notices name each call that started to wait.
    pub fn poll(&mut self, ctx: &egui::Context) -> Vec<Notice> {
        let generation = self.actors.waiting_generation();
        if self.seen == Some(generation) {
            return Vec::new();
        }
        self.seen = Some(generation);
        let pending = self.actors.approvals(ApprovalFilter { actor: None, pending: true }, (self.now)());
        let pending: Vec<Held> = pending.into_iter().map(|approval| self.held(approval)).collect();
        let notices: Vec<Notice> = pending
            .iter()
            .filter(|h| !self.pending.iter().any(|known| known.approval.id == h.approval.id))
            .map(|h| Notice {
                tone: Tone::Warn,
                text: format!("{} waits for your answer: {}", h.who, h.approval.path.as_str()),
            })
            .collect();
        if !notices.is_empty() {
            self.arrived = Some(ctx.input(|i| i.time));
        }
        self.pending = pending;
        notices
    }

    /// The approvals that wait, newest first.
    pub fn ids(&self) -> impl Iterator<Item = ApprovalId> + '_ {
        self.pending.iter().map(|h| h.approval.id)
    }

    /// The badge on the Agents tab this frame: how many calls wait. It blinks for a while after a call starts to
    /// wait (shown, then 0, which hides it), and stays on under reduced motion.
    pub fn tab_badge(&self, ctx: &egui::Context) -> u32 {
        let calls = u32::try_from(self.pending.len()).expect("at most APPROVALS_MAX calls wait");
        let Some(arrived) = self.arrived else { return calls };
        let since = Duration::from_secs_f64((ctx.input(|i| i.time) - arrived).max(0.0));
        if ve_theme::motion::reduced_in(ctx) || calls == 0 || since >= Duration::from(RAIL_BLINK) {
            return calls;
        }
        let half = Duration::from(crate::BLINK);
        ctx.request_repaint_after(half);
        if (since.as_millis() / half.as_millis()).is_multiple_of(2) {
            calls
        } else {
            0
        }
    }

    /// The Agents tab of the app's left panel: the calls that wait, and the button that opens the Agents panel,
    /// disabled while `open_here` (the panel is open on the page shown). True when the person asked to open it.
    pub fn tab_ui(&self, ui: &mut Ui, open_here: bool) -> bool {
        let why_not = open_here.then_some("The Agents panel is open on this page already");
        let open = ui
            .add_enabled(why_not.is_none(), egui::Button::new(format!("Open the {AGENTS_TITLE} panel")))
            .on_hover_text("Open the Agents panel on this page: answer the calls, grants, the policy, the stop");
        let open = match why_not {
            Some(why) => open.on_disabled_hover_text(why),
            None => open,
        };
        let asked = open.clicked();
        ui.add_space(ui.spacing().item_spacing.y);
        match self.pending.len() {
            0 => ui.muted_label("No call waits for your answer."),
            1 => ui.label("1 call waits for your answer:"),
            n => ui.label(format!("{n} calls wait for your answer:")),
        };
        for held in &self.pending {
            ui.label(format!("{}: {}", held.who, held.approval.path.as_str()))
                .on_hover_text("A call held by the policy until you answer it in the Agents panel");
        }
        asked
    }

    fn held(&self, approval: ApprovalOwned) -> Held {
        let who = self
            .actors
            .get(approval.actor)
            .map_or_else(|| "An agent".to_owned(), |a| a.name.as_str().to_owned());
        Held { approval, who }
    }
}
