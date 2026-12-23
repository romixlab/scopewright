//! The calls waiting for the person, watched for the app's shell: their count on the bottom bar, its blink, and a
//! notice for each call that starts to wait.
//!
//! Cheap enough for every frame: it reads the actors' waiting generation, an atomic, and lists the approvals only
//! when that moved. The actors wake the window when a call starts or stops waiting, also while it is idle.

use crate::Notice;
use crate::model::Now;
use std::sync::Arc;
use sw_actors::Actors;
use sw_api::sw_actors_api::ApprovalFilter;
use sw_api::sw_api_types::{ApprovalId, ApprovalOwned};
use ve_theme::{Tone, motion};
use ww_si::Count;
use ww_si::units::Entry;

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
        actors.wake_on_waiting(ve_basics::calls::waker(ctx));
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

    /// The approvals the actor called `who` waits on, newest first.
    pub fn of(&self, who: &str) -> impl Iterator<Item = &ApprovalOwned> {
        self.pending.iter().filter(move |h| h.who == who).map(|h| &h.approval)
    }

    /// How many calls wait.
    pub fn count(&self) -> Count<Entry, u32> {
        Count::new(u32::try_from(self.pending.len()).expect("at most APPROVALS_MAX calls wait"))
    }

    /// Whether the count is lit this frame: while calls wait, blinking for a while after one starts to wait, then
    /// steady; steady at once under reduced motion.
    pub fn is_lit(&self, ctx: &egui::Context) -> bool {
        !self.pending.is_empty() && self.arrived.is_none_or(|arrived| motion::blink_after_in(ctx, arrived))
    }

    fn held(&self, approval: ApprovalOwned) -> Held {
        let who = self
            .actors
            .get(approval.actor)
            .map_or_else(|| "An agent".to_owned(), |a| a.name.as_str().to_owned());
        Held { approval, who }
    }
}
