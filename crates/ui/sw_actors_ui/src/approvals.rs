//! The calls that wait for the person, each a card with Approve once, Grant for this session and Refuse, and the
//! answered ones under a fold.

use crate::model::{Command, Shown};
use crate::{Ask, Waiting, actors, is_pending, text};
use egui::{Align, Button, Rect, RichText, Sense, TextEdit, TextWrapMode, Ui};
use sw_api::sw_api_types::{
    ActorInfoOwned, ActorKind, AnswerOwned, ApprovalId, ApprovalOwned, ApprovalStateOwned, Effects, GrantEnd, REASON_MAX, SessionTime,
};
use ve_theme::props::Group;
use ve_theme::{ActionButton, Tip, Tokens, Tone, UiExt as _};
use ww_api::prelude::MaxLen;

/// The width of the field for a refusal's reason.
const REASON_WIDTH_POINTS: f32 = 160.0;

/// The reasons typed for refusing the calls that wait, kept while each waits.
#[derive(Debug, Default)]
pub(crate) struct Reasons {
    typed: Vec<(ApprovalId, String)>,
}

impl Reasons {
    /// The reason typed for `id`, empty at first.
    fn of(&mut self, id: ApprovalId) -> &mut String {
        let at = match self.typed.iter().position(|(a, _)| *a == id) {
            Some(at) => at,
            None => {
                self.typed.push((id, String::new()));
                self.typed.len() - 1
            }
        };
        &mut self.typed[at].1
    }

    /// Forgets the reasons of calls that no longer wait.
    pub(crate) fn keep(&mut self, approvals: &[ApprovalOwned]) {
        self.typed.retain(|(id, _)| approvals.iter().any(|a| a.id == *id && is_pending(&a.state)));
    }
}

/// "Waiting for you": a card per call that waits, newest first. Scrolls until the card `sought` is in view.
pub(crate) fn waiting(
    ui: &mut Ui,
    shown: &Shown,
    now: SessionTime,
    (reasons, sought): (&mut Reasons, &mut Option<ApprovalId>),
    asks: &mut Vec<Ask>,
) {
    let waiting: Vec<&ApprovalOwned> = shown.approvals.iter().filter(|a| is_pending(&a.state)).collect();
    ui.section_header(
        format!("Waiting for you ({})", waiting.len()),
        "Calls the policy says to ask about. Each waits until you answer it, or it expires and is refused",
    );
    if waiting.is_empty() {
        ui.muted_label("No call waits. A call the policy marks Ask waits here for your answer.");
        return;
    }
    let lit = ve_theme::motion::blink(ui);
    for approval in waiting {
        let drawn = ui.push_id(approval.id.0, |ui| {
            let reason = reasons.of(approval.id);
            card(ui, &shown.actors, approval, now, reason, lit, asks);
        });
        if *sought == Some(approval.id) {
            let card = drawn.response.rect;
            if ui.is_visible() && is_in_view(card, ui.clip_rect()) {
                *sought = None;
            } else {
                ui.scroll_to_rect(card, Some(Align::Min));
            }
        }
        ui.add_space(Tokens::of_ui(ui).space.s);
    }
}

/// Whether `card` shows whole in `view`, or fills the view from near its top when it is the higher one.
fn is_in_view(card: Rect, view: Rect) -> bool {
    let is_whole = view.top() <= card.top() && card.bottom() <= view.bottom();
    let is_from_top = view.top() <= card.top() && card.top() <= view.top() + view.height() / 4.0;
    is_whole || (card.height() > view.height() && is_from_top)
}

fn card(
    ui: &mut Ui,
    actors: &[ActorInfoOwned],
    approval: &ApprovalOwned,
    now: SessionTime,
    reason: &mut String,
    lit: bool,
    asks: &mut Vec<Ask>,
) {
    Group::untitled().raised().edge(lit.then_some(Tone::Warn)).show(ui, |ui| {
        head(ui, actors, approval, now);
        what(ui, approval);
        answers(ui, actors, approval, reason, asks);
    });
}

fn head(ui: &mut Ui, actors: &[ActorInfoOwned], approval: &ApprovalOwned, now: SessionTime) {
    ui.horizontal_wrapped(|ui| {
        actors::name(ui, actors, approval.actor);
        ui.badge("waiting", Tone::Warn, "This call waits for your answer");
        let left = ui.muted_label(format!("{} left", text::left(now, approval.expires)));
        Tip::new("Time left")
            .text("Minutes and seconds until the call expires unanswered and is refused")
            .show(left);
    });
}

fn what(ui: &mut Ui, approval: &ApprovalOwned) {
    called(ui, approval);
    sw_panels::whole(ui, approval, approval.args.as_str());
    ui.horizontal_wrapped(|ui| {
        place(ui, approval);
        effects(ui, approval.effects);
    });
}

/// The device and the project the call of `approval` is for.
pub(crate) fn place(ui: &mut Ui, approval: &ApprovalOwned) {
    let device = ui.muted_label(format!("on {}", Waiting::device(approval)));
    let key = approval.device.as_ref().map(|key| sw_panels::shown(key.0.as_str()));
    let about = key.map_or_else(
        || "The device the command goes to".to_owned(),
        |key| format!("The device the command goes to: {key}. With another device in its place, the call does not run"),
    );
    Tip::new("Device").text(about).show(device);
    let project = ui.muted_label(sw_panels::project_of(approval));
    Tip::new("Project").text("The project the call is for. It runs there, or not at all").show(project);
    if let Some(pc) = &approval.runs_on {
        let about = "The program that asks, or that started or wrote the script, runs on this other PC. What it asks for happens here";
        ui.badge(format!("runs on {}", sw_panels::shown_name(pc)), Tone::Accent, about);
    }
}

/// The path of the command `approval` is about.
fn called(ui: &mut Ui, approval: &ApprovalOwned) {
    let path = ui.label(RichText::new(approval.path.as_str()).monospace());
    Tip::new("Command").text("The command it called").show(path);
}

/// A badge per effect of `set`, each saying what it means.
pub(crate) fn effects(ui: &mut Ui, set: Effects) {
    for (bit, name) in Effects::NAMED {
        if set.contains(bit) {
            ui.badge(name, Tone::Neutral, text::effect_help(bit));
        }
    }
    if !set.unknown().is_empty() {
        ui.badge(set.unknown().to_string(), Tone::Crit, text::effect_help(set.unknown()));
    }
}

fn answers(ui: &mut Ui, actors: &[ActorInfoOwned], approval: &ApprovalOwned, reason: &mut String, asks: &mut Vec<Ask>) {
    let who = text::actor_name(actors, approval.actor);
    let path = approval.path.as_str();
    let off = sw_panels::refusal_only(approval);
    ui.horizontal_wrapped(|ui| {
        // a button too wide for the line moves to the next one whole, its text never broken
        ui.style_mut().wrap_mode = Some(TextWrapMode::Extend);
        let (approve, runs) = sw_panels::approve(approval);
        let once = ActionButton::new(approve, runs).primary();
        if ui.add(once.disabled_because(off.as_deref())).clicked() {
            let what = format!("Approve {path} for {who}");
            asks.push(Ask { command: Command::Answer(approval.id, AnswerOwned::Once), what });
        }
        let device = Waiting::device(approval);
        let allow = format!("{}. Revoke it under Grants", Waiting::grant_help(approval, &who));
        let no_grant = sw_panels::no_grant(approval);
        let grant = ui.add_enabled(no_grant.is_none(), Button::new(Waiting::grant(approval)));
        let tip = Tip::new("Grant for this session").text(allow).off_because(no_grant.as_deref());
        if tip.show(grant).clicked() {
            let answer = AnswerOwned::Grant { ends: GrantEnd::SessionEnd };
            asks.push(Ask {
                command: Command::Answer(approval.id, answer),
                what: format!("Grant {device} to {who}"),
            });
        }
        always(ui, approval, &who, asks);
    });
    // on a line of its own: a button in the danger colour does not move to the next line by itself
    ui.horizontal(|ui| {
        let field = TextEdit::singleline(reason).hint_text("Why refused (optional)").char_limit(REASON_MAX);
        let field = ui.add(field.desired_width(REASON_WIDTH_POINTS));
        Tip::new("Why refused").text("The reason the agent gets with the refusal").show(field);
        if ui
            .danger_button(
                "Refuse",
                "Refuses this call; the agent gets your reason. The same command asks again after 10 s, later each time",
            )
            .clicked()
        {
            let why = MaxLen::new(sw_actors::clipped(reason, REASON_MAX)).expect("clipped to REASON_MAX");
            let answer = AnswerOwned::Refuse { why };
            asks.push(Ask {
                command: Command::Answer(approval.id, answer),
                what: format!("Refuse {path} for {who}"),
            });
        }
        silence(ui, actors, approval, asks);
    });
}

/// "Always on this PC". It never has the keyboard: Tab passes it, and neither Enter nor Space clicks it.
fn always(ui: &mut Ui, approval: &ApprovalOwned, who: &str, asks: &mut Vec<Ask>) {
    let why_not = sw_panels::no_always(approval);
    let button = ui.add_enabled(why_not.is_none(), Button::new(Waiting::always(approval)).sense(Sense::CLICK));
    let tip = Tip::new("Always on this PC").text(Waiting::always_help(approval)).off_because(why_not.as_deref());
    if tip.show(button).clicked() {
        asks.push(Ask {
            command: Command::Answer(approval.id, AnswerOwned::Always),
            what: match &approval.reads {
                Some(_) => format!("Always let {who} read files"),
                None => format!("Always allow {} for {who}", Waiting::device(approval)),
            },
        });
    }
}

/// "Silence", for an agent or a tool whose questions are too many: a person is never silenced.
fn silence(ui: &mut Ui, actors: &[ActorInfoOwned], approval: &ApprovalOwned, asks: &mut Vec<Ask>) {
    let is_person = actors.iter().any(|actor| actor.id == approval.actor && actor.kind == ActorKind::Person);
    let help = "Refuses this call and all that wait from the same actor, and each later one that would ask you. A script's \
                silences the agent that started it. What needs no answer still runs. Let it ask, in its row, undoes it";
    let why_not = is_person.then_some("A person is never silenced: only agents and tools are");
    if ui.add(ActionButton::new("Silence", help).disabled_because(why_not)).clicked() {
        asks.push(Ask {
            command: Command::Silence(approval.actor),
            what: format!("Silence {}", text::actor_name(actors, approval.actor)),
        });
    }
}

/// The answered, expired and withdrawn calls, under a fold.
pub(crate) fn answered(ui: &mut Ui, shown: &Shown) {
    let answered: Vec<&ApprovalOwned> = shown.approvals.iter().filter(|a| !is_pending(&a.state)).collect();
    if answered.is_empty() {
        return;
    }
    let header = format!("{} answered calls", answered.len());
    let (fold, _) = ve_basics::fold_rest(ui, "sw_actors_ui::answered", header, |ui| {
        for approval in answered {
            ui.push_id(approval.id.0, |ui| {
                ui.horizontal_wrapped(|ui| {
                    actors::name(ui, &shown.actors, approval.actor);
                    called(ui, approval);
                    let (tone, said, help) = outcome(&shown.actors, &approval.state);
                    ui.badge(said, tone, help);
                });
            });
        }
    });
    Tip::new("Answered calls")
        .text("Calls that asked earlier in this session, newest first, and how each ended")
        .show(fold);
}

fn outcome(actors: &[ActorInfoOwned], state: &ApprovalStateOwned) -> (Tone, String, String) {
    match state {
        ApprovalStateOwned::Pending => (Tone::Warn, "waiting".to_owned(), "Waits for an answer".to_owned()),
        ApprovalStateOwned::Approved { by, grant } => {
            let by = text::actor_name(actors, *by);
            let help = match grant {
                Some(_) => format!("{by} approved it and allowed more calls like it"),
                None => format!("{by} approved this call once"),
            };
            (Tone::Good, "approved".to_owned(), help)
        }
        ApprovalStateOwned::Refused { by, why } => {
            let by = text::actor_name(actors, *by);
            (Tone::Crit, "refused".to_owned(), format!("{by} refused it: {}", why.as_str()))
        }
        ApprovalStateOwned::Expired => (Tone::Off, "expired".to_owned(), "Nobody answered in time; refused".to_owned()),
        ApprovalStateOwned::Withdrawn => (
            Tone::Off,
            "withdrawn".to_owned(),
            "The call went away before an answer: its agent was stopped or changed project, or its role got another device".to_owned(),
        ),
        ApprovalStateOwned::Unknown(_) => (Tone::Neutral, "unknown".to_owned(), "A state this build does not know".to_owned()),
    }
}
