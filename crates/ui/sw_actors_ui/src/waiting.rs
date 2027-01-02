//! The calls waiting for the person, watched for the app's shell: their count on the bottom bar, its blink, and the
//! news of each call that starts to wait and of how it ended.
//!
//! Cheap enough for every frame: it reads the actors' waiting generation, an atomic, and lists the approvals only
//! when that moved. The actors wake the window when a call starts or stops waiting, also while it is idle.
//!
//! An agent's tile reads its own agent's calls here too and draws them in the panel's words (AI-29).

use crate::model::Now;
use crate::{News, approvals, text};
use egui::{RichText, Ui};
use std::sync::Arc;
use std::time::Duration;
use sw_across::WindowId;
use sw_actors::{Actors, Watching};
use sw_api::sw_actors_api::ApprovalFilter;
use sw_api::sw_api_types::{AnswerOwned, ApprovalId, ApprovalOwned, ApprovalStateOwned, Effects, KeepsOwned};
use ve_theme::{Tip, UiExt as _, motion};
use ww_api::prelude::MaxLen;
use ww_si::units::Entry;
use ww_si::{Count, Millis};

/// How often a watch looks by itself when the actors have no place for one more waker.
const LOOK_EVERY: Millis<u32> = Millis::new(1_000);

/// How long the entry of the bottom bar keeps its place once no call waits: a click meant for it still lands on it.
const LINGERS: Duration = Duration::from_secs(10);

/// A call that waits, with its actor's name.
struct Held {
    approval: ApprovalOwned,
    who: String,
}

/// The calls waiting for the person, as the shell shows them.
pub struct Waiting {
    actors: Arc<Actors>,
    now: Now,
    /// The window the actors wake, and the wakes; `None` while they have no place for one more.
    woken: Option<(WindowId, Watching)>,
    seen: Option<u64>,
    pending: Vec<Held>,
    /// When the newest call started to wait, on the window's clock (egui's input time, in seconds).
    arrived: Option<f64>,
    /// When the last call stopped waiting, on the same clock; `None` while one waits.
    ended: Option<f64>,
}

impl Waiting {
    /// Watches the calls held by `actors`, counting time by the session clock `now`; repaints the window of `ctx`
    /// when a call starts or stops waiting.
    pub fn new(actors: Arc<Actors>, now: Now, ctx: &egui::Context) -> Self {
        let mut waiting = Self {
            actors,
            now,
            woken: None,
            seen: None,
            pending: Vec::new(),
            arrived: None,
            ended: None,
        };
        waiting.stay_woken(ctx);
        waiting
    }

    /// Has the actors wake the window of `ctx`, which is another one after a tile moved; without a place for one more
    /// waker, a frame is due soon instead.
    fn stay_woken(&mut self, ctx: &egui::Context) {
        let window = WindowId::of(ctx);
        if self.woken.as_ref().is_some_and(|(woken, _)| *woken == window) {
            return;
        }
        // The clock of another window does not fit; the blink of a call that started before is over.
        self.arrived = None;
        self.ended = None;
        // The old place is free before a new one is asked for.
        self.woken = None;
        match self.actors.wake_on_waiting(ve_basics::calls::waker(ctx)) {
            Ok(watching) => self.woken = Some((window, watching)),
            Err(_full) => ctx.request_repaint_after(LOOK_EVERY.into()),
        }
    }

    /// Takes in what changed since the last frame: the calls that stopped waiting, then those that started, oldest first.
    pub fn poll(&mut self, ctx: &egui::Context) -> Vec<News> {
        self.stay_woken(ctx);
        let generation = self.actors.waiting_generation();
        if self.seen == Some(generation) {
            return Vec::new();
        }
        self.seen = Some(generation);
        let pending = self.actors.approvals(ApprovalFilter { actor: None, pending: true }, (self.now)());
        let pending: Vec<Held> = pending.into_iter().map(|approval| self.held(approval)).collect();
        let known = |held: &[Held], id: ApprovalId| held.iter().any(|h| h.approval.id == id);
        let over: Vec<&Held> = self.pending.iter().filter(|h| !known(&pending, h.approval.id)).collect();
        let mut news = self.ended(&over);
        let started = pending.iter().rev().filter(|h| !known(&self.pending, h.approval.id));
        let before = news.len();
        news.extend(started.map(|h| News::Waits {
            call: h.approval.id,
            text: format!("{} waits for your answer: {}", h.who, on_device(&h.approval)),
        }));
        if news.len() > before {
            self.arrived = Some(ctx.input(|i| i.time));
        }
        if !pending.is_empty() {
            self.ended = None;
        } else if !self.pending.is_empty() {
            self.ended = Some(ctx.input(|i| i.time));
        }
        self.pending = pending;
        news
    }

    /// How each call of `over`, which waited, ended.
    fn ended(&self, over: &[&Held]) -> Vec<News> {
        if over.is_empty() {
            return Vec::new();
        }
        let settled = self.actors.approvals(ApprovalFilter { actor: None, pending: false }, (self.now)());
        let connected = self.actors.list();
        let told = over.iter().map(|h| {
            let call = h.approval.id;
            let state = settled.iter().find(|a| a.id == call).map(|a| &a.state);
            let is_here = connected.iter().any(|actor| actor.id == h.approval.actor);
            News::Ended {
                call,
                text: format!("{}: {}, {}", h.who, on_device(&h.approval), end_in_words(state, is_here)),
            }
        });
        told.collect()
    }

    /// The approvals that wait, newest first.
    pub fn ids(&self) -> impl Iterator<Item = ApprovalId> + '_ {
        self.pending.iter().map(|h| h.approval.id)
    }

    /// The approvals the actor called `who` waits on, newest first.
    pub fn of(&self, who: &str) -> impl Iterator<Item = &ApprovalOwned> {
        self.pending.iter().filter(move |h| h.who == who).map(|h| &h.approval)
    }

    /// The time `approval` has left, as "4:05"; `None` once it ran out.
    pub fn left(&self, approval: &ApprovalOwned) -> Option<String> {
        let now = (self.now)();
        (now < approval.expires).then(|| text::left(now, approval.expires))
    }

    /// Draws what the actor called `who` asks for with `approval`: the command in words, its device and project, its
    /// effects and the time left, then its path and its arguments.
    pub fn about(&self, ui: &mut Ui, who: &str, approval: &ApprovalOwned) {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(format!("{who} asks to run {}", in_words(approval))).strong());
            approvals::place(ui, approval);
            approvals::effects(ui, approval.effects);
            let left = self.left(approval).unwrap_or_else(|| "0:00".to_owned());
            Tip::new("Time left")
                .text("Minutes and seconds until the call expires unanswered and is refused")
                .show(ui.muted_label(format!("{left} left")));
        });
        let path = ui.label(RichText::new(approval.path.as_str()).monospace());
        Tip::new("Command").text("The command it called").show(path);
        sw_panels::whole(ui, approval, approval.args.as_str());
    }

    /// The device `approval` is about, by its role, or "the app".
    pub fn device(approval: &ApprovalOwned) -> &str {
        approval.role.as_ref().map_or("the app", |role| role.0.as_str())
    }

    /// What a grant made with the answer to `approval` is for, as its button says it: "Grant pw0 actuate for this session".
    pub fn grant(approval: &ApprovalOwned) -> String {
        match approval.grants {
            Some(effects) => format!("Grant {} {effects} for this session", Self::device(approval)),
            None => "Grant for this session".to_owned(),
        }
    }

    /// What such a grant lets the actor called `who` do.
    pub fn grant_help(approval: &ApprovalOwned, who: &str) -> String {
        let (device, effects) = (Self::device(approval), approval.grants.unwrap_or(approval.effects));
        format!(
            "Runs this call, and lets {who} make every call on {device} that asks for {effects} without asking until the \
             session ends. Calls that may cut a recording, open or delete a project, delete a tape, change what all share, or \
             write a file that agents follow still ask each time"
        )
    }

    /// What a yes to `approval` that is kept on this PC is for, as its button says it: "Always on this PC: pw0 actuate".
    pub fn always(approval: &ApprovalOwned) -> String {
        if approval.reads.is_some() {
            return "Always on this PC: read files".to_owned();
        }
        match approval.grants {
            Some(effects) => format!("Always on this PC: {} {effects}", Self::device(approval)),
            None => "Always on this PC".to_owned(),
        }
    }

    /// What such a yes lets which program do.
    pub fn always_help(approval: &ApprovalOwned) -> String {
        let program = match &approval.keeps {
            KeepsOwned::For { program } => sw_panels::shown_name(program),
            KeepsOwned::Not { .. } | KeepsOwned::Unknown(_) => "the agent's program".to_owned(),
        };
        let pc = approval.runs_on.as_ref().map_or_else(|| "this PC".to_owned(), |pc| sw_panels::shown_name(pc));
        if approval.reads.is_some() {
            return format!(
                "Runs this call, and from now on lets every {program} that runs on {pc} read any file of this PC that you can \
                 read, private ones too: in every project and after a restart. What else such a call does still asks. Take it \
                 back in Settings, Agents"
            );
        }
        let (device, effects) = (Self::device(approval), approval.grants.unwrap_or(approval.effects));
        let loses = if effects.contains(Effects::DESTRUCTIVE) {
            ". Such calls can lose data"
        } else {
            ""
        };
        format!(
            "Runs this call, and from now on every call on {device} that asks for {effects}, of every {program} that runs on {pc}: \
             in every project and after a restart{loses}. What asks each time still does. Take it back in Settings, Agents"
        )
    }

    /// The answer that refuses a call and gives no reason.
    pub fn refusal() -> AnswerOwned {
        AnswerOwned::Refuse { why: MaxLen::new(String::new()).expect("an empty reason fits") }
    }

    /// How many calls wait.
    pub fn count(&self) -> Count<Entry, u32> {
        Count::new(u32::try_from(self.pending.len()).expect("at most APPROVALS_MAX calls wait"))
    }

    /// Whether no call waits since [LINGERS] at most; the window of `ctx` draws again when that is over.
    pub fn is_over(&self, ctx: &egui::Context) -> bool {
        let Some(ended) = self.ended else { return false };
        let left = LINGERS.as_secs_f64() - (ctx.input(|i| i.time) - ended);
        if left <= 0.0 {
            return false;
        }
        ctx.request_repaint_after(Duration::from_secs_f64(left));
        true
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
            .map_or_else(|| "An agent".to_owned(), |a| sw_panels::shown_name(&a.name));
        Held { approval, who }
    }
}

/// How a call that waited ended, by the `state` its approval has now; `None` for one the session no longer lists.
/// `is_here`: its caller is still connected.
fn end_in_words(state: Option<&ApprovalStateOwned>, is_here: bool) -> &'static str {
    match state {
        Some(ApprovalStateOwned::Approved { .. }) => "approved",
        Some(ApprovalStateOwned::Refused { .. }) => "refused",
        Some(ApprovalStateOwned::Expired) => "expired without an answer",
        Some(ApprovalStateOwned::Withdrawn) if !is_here => "withdrawn, as its caller left",
        Some(ApprovalStateOwned::Withdrawn) => "withdrawn before an answer",
        Some(ApprovalStateOwned::Pending | ApprovalStateOwned::Unknown(_)) | None => "no longer waits",
    }
}

/// The command of `approval` in words, with its device if it has one: "plug vbus cycle on pw0".
fn on_device(approval: &ApprovalOwned) -> String {
    let words = in_words(approval);
    match &approval.role {
        Some(role) => format!("{words} on {}", role.0.as_str()),
        None => words,
    }
}

/// The command of `approval` in words, without its device: "plug vbus cycle" of `devices.pw0.plug.vbus_cycle`.
fn in_words(approval: &ApprovalOwned) -> String {
    let path = approval.path.as_str();
    let on_device = approval.role.as_ref().and_then(|role| {
        let of_role = path.strip_prefix("devices.")?.strip_prefix(role.0.as_str())?;
        of_role.strip_prefix('.')
    });
    on_device.unwrap_or(path).replace(['.', '_'], " ")
}
