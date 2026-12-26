//! The approval strip (AI-29): the call the tile's agent waits on, in the row under its terminal.
//!
//! The person may be typing into the terminal, or about to click it, when the strip appears. So its buttons sleep first
//! (`foot.rs`), and no key reaches them.

use crate::foot::{Front, sleeps};
use egui::{Button, Color32, Context, Response, ScrollArea, Sense, Stroke, TextWrapMode, Ui};
use std::sync::Arc;
use sw_actors_ui::Waiting;
use sw_api::sw_api_types::{AnswerOwned, ApprovalId, ApprovalOwned, GrantEnd};
use sw_commands::Commands;
use sw_panels::{Api, Started, window_time};
use ve_basics::FoldRest;
use ve_basics::calls::im_promise::Spec;
use ve_theme::props::{Group, notice};
use ve_theme::{ActionButton, Tip, Tokens, Tone, UiExt as _};
use ww_si::Millis;

/// Why the buttons are off while they sleep.
const ASLEEP: &str = "the call just appeared. The buttons wake after half a second, so a click meant for the terminal \
                      answers nothing";

/// How often the time left is drawn anew.
const COUNTDOWN: Millis<u32> = Millis::new(1_000);

/// How long the strip says that an answer was not taken.
const FAILURE_SHOWN: Millis<u64> = Millis::new(10_000);

/// The height the calls behind the oldest take at most when unfolded; more scroll, so the terminal keeps its room.
const LATER_HEIGHT_MAX_POINTS: f32 = 160.0;

/// The calls one tile's agent waits on.
pub(crate) struct Strip {
    waiting: Waiting,
    api: Api,
    /// The answers on their way: each comes back taken, or with why not.
    answers: Started<Result<(), String>>,
    /// The call whose buttons show.
    front: Option<Front<ApprovalId>>,
    /// Why the last answer was not taken, and when that came.
    failed: Option<(Millis<u64>, String)>,
}

impl Strip {
    /// Watches the calls of the session of `commands`; answers go through `api`, as the person. The window of
    /// `ctx` is drawn when a call comes or goes.
    pub(crate) fn new(commands: &Commands, api: Api, ctx: &Context) -> Self {
        let now = commands.clone();
        Self {
            waiting: Waiting::new(Arc::clone(commands.actors()), Arc::new(move || now.now()), ctx),
            answers: Started::new(),
            api,
            front: None,
            failed: None,
        }
    }

    /// Takes in the calls that came or went and the answers that arrived; whether there is something to draw for the agent
    /// `name`.
    pub(crate) fn wants(&mut self, ctx: &Context, name: &str) -> bool {
        self.poll(ctx);
        let waiting = &self.waiting;
        self.failed.is_some() || waiting.of(name).any(|call| waiting.left(call).is_some())
    }

    /// Draws the oldest call the agent `name` waits on with its answers, and those behind it under a fold; nothing while
    /// none waits. It takes no key: the keyboard stays with the program.
    pub(crate) fn ui(&mut self, ui: &mut Ui, name: &str) {
        let waiting = &self.waiting;
        let calls: Vec<&ApprovalOwned> = waiting.of(name).filter(|call| waiting.left(call).is_some()).collect();
        let Some((oldest, later)) = calls.split_last() else {
            self.front = None;
            return self.failure(ui);
        };
        ui.ctx().request_repaint_after(COUNTDOWN.into());
        let asleep = sleeps(&mut self.front, oldest.id, ui.ctx());
        let off = if self.answers.is_empty() {
            asleep.then_some(ASLEEP)
        } else {
            Some("your answer is on its way")
        };
        let card = Group::untitled().raised().edge(Some(Tone::Warn)).show(ui, |ui| {
            ui.badge(
                "waiting for you",
                Tone::Warn,
                "The agent's call waits until you answer it, or it expires and is refused",
            );
            waiting.about(ui, name, oldest);
            let answer = answers(ui, name, oldest, off);
            behind(ui, waiting, name, later);
            answer
        });
        let id = oldest.id;
        if let Some(answer) = card.inner {
            self.send(ui.ctx(), id, answer);
        }
        self.failure(ui);
    }

    /// Takes in the calls that came or went and the answers that arrived.
    fn poll(&mut self, ctx: &Context) {
        for answered in self.answers.poll() {
            let why = match answered {
                Ok(taken) => taken.err(),
                Err(failure) => Some(failure.to_string()),
            };
            self.failed = why.map(|why| (window_time(ctx), why));
        }
        // The app's shell says the notices.
        let _said_by_the_shell = self.waiting.poll(ctx);
    }

    /// Sends `answer` to the call `id`, as the person.
    fn send(&mut self, ctx: &Context, id: ApprovalId, answer: AnswerOwned) {
        let api = &self.api;
        let make = move |api| {
            let answer = answer.clone();
            async move { sw_actors_ui::answer(api, id, answer).await }
        };
        let sent = self.answers.start(|| sw_panels::run(api, Spec::command("strip.answer"), make));
        self.failed = sent.err().map(|full| (window_time(ctx), full.to_string()));
        ctx.request_repaint();
    }

    /// Says for a while why the last answer was not taken, also when its call is gone. Under the buttons, which stay where
    /// they are when it goes.
    fn failure(&mut self, ui: &mut Ui) {
        let Some((at, why)) = &self.failed else { return };
        let rest = FAILURE_SHOWN.saturating_sub(window_time(ui.ctx()).saturating_sub(*at));
        if rest == Millis::new(0) {
            self.failed = None;
            return;
        }
        notice(ui, Tone::Crit, format!("Your answer was not taken: {why}"));
        ui.ctx().request_repaint_after(rest.into());
    }
}

/// An answer the person can give.
struct Offer {
    text: String,
    /// Its name on the card it shows on hover.
    name: &'static str,
    about: String,
    /// The colour it is filled with, if it stands out.
    fill: Option<Color32>,
    answer: AnswerOwned,
}

/// The answers to `call` of the agent `who`, in the words of the Agents panel, off for the reason `off`; the one clicked.
/// A call that is not shown whole can only be refused.
fn answers(ui: &mut Ui, who: &str, call: &ApprovalOwned, off: Option<&str>) -> Option<AnswerOwned> {
    let colors = Tokens::of_ui(ui).colors;
    let (approve, runs) = sw_panels::approve(call);
    let offers = [
        Offer {
            text: approve.to_owned(),
            name: approve,
            about: runs.to_owned(),
            fill: Some(colors.primary),
            answer: AnswerOwned::Once,
        },
        Offer {
            text: Waiting::grant(call),
            name: "Grant for this session",
            about: format!("{}. Revoke it under Grants in the Agents panel", Waiting::grant_help(call, who)),
            fill: None,
            answer: AnswerOwned::Grant { ends: GrantEnd::SessionEnd },
        },
        Offer {
            text: Waiting::always(call),
            name: "Always on this PC",
            about: Waiting::always_help(call),
            fill: None,
            answer: AnswerOwned::Always,
        },
        Offer {
            text: "Refuse".to_owned(),
            name: "Refuse",
            about: "Refuses this call. The Agents panel also gives the agent a reason, or silences it".to_owned(),
            fill: Some(colors.crit),
            answer: Waiting::refusal(),
        },
    ];
    let (not_whole, no_grant, no_always) = (sw_panels::refusal_only(call), sw_panels::no_grant(call), sw_panels::no_always(call));
    // A press that began on another call's button, or on a sleeping one, is no click on these: they are other widgets.
    ui.push_id((call.id.0, off.is_some()), |ui| {
        ui.horizontal_wrapped(|ui| {
            // a button too wide for the line moves to the next one whole, its text never broken
            ui.style_mut().wrap_mode = Some(TextWrapMode::Extend);
            let mut given = None;
            for offer in offers {
                let why_not = match offer.answer {
                    AnswerOwned::Refuse { .. } => None,
                    AnswerOwned::Grant { .. } => no_grant.as_deref(),
                    AnswerOwned::Always => no_always.as_deref(),
                    AnswerOwned::Once | AnswerOwned::Unknown(_) => not_whole.as_deref(),
                };
                if is_taken(ui, &offer, off.or(why_not)) {
                    given = Some(offer.answer);
                }
            }
            given
        })
        .inner
    })
    .inner
}

/// Draws the button of `offer`; whether it was clicked.
fn is_taken(ui: &mut Ui, offer: &Offer, off: Option<&str>) -> bool {
    if off.is_some() {
        ui.add(ActionButton::new(offer.text.as_str(), offer.about.as_str()).disabled_because(off));
        return false;
    }
    let response = keyless_button(ui, &offer.text, offer.fill);
    Tip::new(offer.name).text(offer.about.as_str()).show(response).clicked()
}

/// A button that never has the keyboard, filled with `fill` as an [ActionButton] is: Tab passes it, and neither Enter nor
/// Space clicks it.
fn keyless_button(ui: &mut Ui, text: &str, fill: Option<Color32>) -> Response {
    ui.scope(|ui| {
        if let Some(fill) = fill {
            let t = Tokens::of_ui(ui);
            let widgets = &mut ui.visuals_mut().widgets;
            for (state, towards_text) in [
                (&mut widgets.inactive, 0.0),
                (&mut widgets.hovered, 0.15),
                (&mut widgets.active, 0.28),
            ] {
                let shade = fill.lerp_to_gamma(t.colors.text, towards_text);
                state.weak_bg_fill = shade;
                state.bg_fill = shade;
                state.bg_stroke = Stroke::new(t.stroke.thin, shade);
                state.fg_stroke.color = t.on(fill);
            }
        }
        ui.add(Button::new(text).sense(Sense::CLICK))
    })
    .inner
}

/// The calls that wait behind the oldest one, under a fold, the next one first.
fn behind(ui: &mut Ui, waiting: &Waiting, who: &str, later: &[&ApprovalOwned]) {
    let header = match later.len() {
        0 => return,
        1 => "Behind it: 1 call".to_owned(),
        more => format!("Behind it: {more} calls"),
    };
    let mut fold = FoldRest::new(ui, "sw_agent_ui::strip");
    let head = fold.header(ui, header);
    // Not the fold's own body: that slides open, and each step of it is a new size for the program.
    if fold.is_open() {
        let scroll = ScrollArea::vertical().id_salt("sw_agent_ui::strip::later");
        scroll.max_height(LATER_HEIGHT_MAX_POINTS).show(ui, |ui| {
            for call in later.iter().rev() {
                ui.push_id(call.id.0, |ui| waiting.about(ui, who, call));
            }
        });
    }
    Tip::new("Calls behind this one")
        .text("Each comes up here once the one before it is answered. The Agents panel answers them in any order")
        .show(head);
}
