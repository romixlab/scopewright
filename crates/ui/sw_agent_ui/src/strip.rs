//! The approval strip (AI-29): the call the tile's agent waits on, above its terminal and never over it.
//!
//! The person may be typing into the terminal, or about to click it, when the strip appears. So its buttons sleep for
//! [SLEEP] first, no key reaches them, and a click on the strip leaves the keyboard where it was.

use egui::{Button, Color32, Context, Id, Rect, Response, ScrollArea, Sense, Stroke, TextWrapMode, Ui};
use std::sync::Arc;
use sw_actors_ui::Waiting;
use sw_api::sw_api_types::{AnswerOwned, ApprovalId, ApprovalOwned, GrantEnd};
use sw_api::sw_session_api::ChangeKind;
use sw_commands::Commands;
use sw_panels::{Api, Changes, Failed, window_time};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::Spec;
use ve_theme::props::{Group, notice};
use ve_theme::{ActionButton, Tip, Tokens, Tone, UiExt as _};
use ww_si::Millis;

/// How long the buttons sleep after a call appears: a click meant for the terminal answers nothing.
pub(crate) const SLEEP: Millis<u32> = Millis::new(500);

/// Why the buttons are off while they sleep.
const ASLEEP: &str = "the call just appeared. The buttons wake after half a second, so a click meant for the terminal \
                      answers nothing";

/// How often the time left is drawn anew.
const COUNTDOWN: Millis<u32> = Millis::new(1_000);

/// How long the strip says that an answer was not taken.
const FAILURE_SHOWN: Millis<u64> = Millis::new(10_000);

/// The height the calls behind the oldest take at most when unfolded; more scroll, so the terminal keeps its room.
const LATER_HEIGHT_MAX_POINTS: f32 = 160.0;

/// What the strip's calls to the session gave.
enum Told {
    /// An approval opened or settled; [Waiting] reads which.
    Moved,
    /// An answer arrived: taken, or why not.
    Answered(Result<(), String>),
}

/// The call whose buttons show.
#[derive(Clone, Copy)]
struct Front {
    id: ApprovalId,
    /// When it took this place, on the window's clock.
    since: Millis<u64>,
    /// The pass it was drawn in last.
    pass: u64,
}

/// The calls one tile's agent waits on.
pub(crate) struct Strip {
    waiting: Waiting,
    api: Api,
    feed: Feed<Told, Failed, Changes>,
    front: Option<Front>,
    /// Why the last answer was not taken, and when that came.
    failed: Option<(Millis<u64>, String)>,
    /// What had the keyboard when the strip was clicked.
    keyboard: Option<Id>,
}

impl Strip {
    /// Watches the calls of the session of `commands`; answers go through `api`, as the person. The session's change feed
    /// brings the frames, so `ctx` is asked for none here.
    pub(crate) fn new(commands: &Commands, api: Api, _ctx: &Context) -> Self {
        let now = commands.clone();
        Self {
            waiting: Waiting::unwoken(Arc::clone(commands.actors()), Arc::new(move || now.now())),
            feed: sw_panels::following(api.clone(), |what| matches!(what, ChangeKind::Approval(_))),
            api,
            front: None,
            failed: None,
            keyboard: None,
        }
    }

    /// Draws the oldest call the agent `name` waits on with its answers, and those behind it under a fold; nothing while
    /// none waits. It takes no key: the keyboard stays with the program.
    pub(crate) fn ui(&mut self, ui: &mut Ui, name: &str) {
        self.give_keyboard_back(ui.ctx());
        self.poll(ui.ctx());
        let waiting = &self.waiting;
        let calls: Vec<&ApprovalOwned> = waiting.of(name).filter(|call| waiting.left(call).is_some()).collect();
        let Some((oldest, later)) = calls.split_last() else {
            self.front = None;
            return self.failure(ui);
        };
        ui.ctx().request_repaint_after(COUNTDOWN.into());
        let asleep = follow(&mut self.front, oldest.id, ui.ctx());
        let off = if self.feed.commands_waiting() > 0 {
            Some("your answer is on its way")
        } else {
            asleep.then_some(ASLEEP)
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
        self.keep_keyboard(ui, card.response.rect);
        if let Some(answer) = card.inner {
            self.send(ui.ctx(), id, answer);
        }
        self.failure(ui);
    }

    /// Takes in the calls that came or went and the answers that arrived.
    fn poll(&mut self, ctx: &Context) {
        let api = &self.api;
        let moved = || sw_panels::run(api, Spec::read("strip.moved"), |_| std::future::ready(Ok(Told::Moved)));
        for told in self.feed.poll(ctx, moved) {
            let why = match told {
                Ok(Told::Moved) => continue,
                Ok(Told::Answered(Ok(()))) => None,
                Ok(Told::Answered(Err(why))) => Some(why),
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
            async move { sw_actors_ui::answer(api, id, answer).await.map(Told::Answered) }
        };
        let sent = self.feed.send(|| sw_panels::run(api, Spec::command("strip.answer"), make));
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

    /// Notes what has the keyboard when the pointer is pressed or let go on the strip at `rect`: egui takes it away then.
    fn keep_keyboard(&mut self, ui: &Ui, rect: Rect) {
        let is_clicked = ui.input(|i| i.pointer.any_pressed() || i.pointer.any_released());
        if is_clicked && ui.rect_contains_pointer(rect) {
            self.keyboard = ui.memory(|memory| memory.focused());
            ui.ctx().request_repaint();
        }
    }

    /// Gives the keyboard back to what had it before the click on the strip, unless something else took it.
    fn give_keyboard_back(&mut self, ctx: &Context) {
        let Some(id) = self.keyboard.take() else { return };
        ctx.memory_mut(|memory| {
            if memory.focused().is_none() {
                memory.request_focus(id);
            }
        });
    }
}

/// Puts the call `id` at the `front`; whether its buttons still sleep. They sleep again after another call was there, and
/// after a pass without the strip, as when its tile was behind another tab.
fn follow(front: &mut Option<Front>, id: ApprovalId, ctx: &Context) -> bool {
    let (now, pass) = (window_time(ctx), ctx.cumulative_pass_nr());
    let known = front.filter(|front| front.id == id && pass.wrapping_sub(front.pass) <= 1);
    let since = known.map_or(now, |front| front.since);
    *front = Some(Front { id, since, pass });
    let rest = Millis::<u64>::new(SLEEP.get().into()).saturating_sub(now.saturating_sub(since));
    let asleep = rest > Millis::new(0);
    if asleep {
        ctx.request_repaint_after(rest.into());
    }
    asleep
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
fn answers(ui: &mut Ui, who: &str, call: &ApprovalOwned, off: Option<&str>) -> Option<AnswerOwned> {
    let colors = Tokens::of_ui(ui).colors;
    let (device, effects) = (Waiting::device(call), call.effects);
    let offers = [
        Offer {
            text: "Approve once".to_owned(),
            name: "Approve once",
            about: "Runs this call only; the next one like it asks again".to_owned(),
            fill: Some(colors.primary),
            answer: AnswerOwned::Once,
        },
        Offer {
            text: format!("Grant {device} {effects} for this session"),
            name: "Grant for this session",
            about: format!(
                "Runs this call, and lets {who} make calls with the effects that asked on {device} without asking \
                 until the session ends. Revoke it under Grants in the Agents panel"
            ),
            fill: None,
            answer: AnswerOwned::Grant { ends: GrantEnd::SessionEnd },
        },
        Offer {
            text: "Refuse".to_owned(),
            name: "Refuse",
            about: "Refuses this call. To give the agent a reason, refuse it in the Agents panel".to_owned(),
            fill: Some(colors.crit),
            answer: Waiting::refusal(),
        },
    ];
    // A press that began on another call's button, or on a sleeping one, is no click on these: they are other widgets.
    ui.push_id((call.id.0, off.is_some()), |ui| {
        ui.horizontal_wrapped(|ui| {
            // a button too wide for the line moves to the next one whole, its text never broken
            ui.style_mut().wrap_mode = Some(TextWrapMode::Extend);
            let mut given = None;
            for offer in offers {
                if is_taken(ui, &offer, off) {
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
        1 => "1 more call waits".to_owned(),
        more => format!("{more} more calls wait"),
    };
    let (fold, _) = ve_basics::fold_rest(ui, "sw_agent_ui::strip", header, |ui| {
        let scroll = ScrollArea::vertical().id_salt("sw_agent_ui::strip::later");
        scroll.max_height(LATER_HEIGHT_MAX_POINTS).show(ui, |ui| {
            for call in later.iter().rev() {
                ui.push_id(call.id.0, |ui| waiting.about(ui, who, call));
            }
        });
    });
    Tip::new("Calls behind this one")
        .text("Each comes up here once the one before it is answered. The Agents panel answers them in any order")
        .show(fold);
}
