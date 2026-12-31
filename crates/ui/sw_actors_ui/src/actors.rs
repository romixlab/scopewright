//! The connected actors with their Stop and Resume, and the one button that stops every agent.

use crate::model::{Command, Shown};
use crate::{Ask, text};
use egui::{Response, Role, Stroke, Ui, WidgetInfo};
use sw_api::sw_api_types::{ActorId, ActorInfoOwned, ActorKind};
use sw_api::sw_view_api::Following;
use ve_theme::menu::LinkButton;
use ve_theme::{ActionButton, Tip, Tokens, Tone, UiExt as _};

/// The switch in the row of an agent or a tool that lets it move the view.
const FOLLOW: &str = "Follow";
/// The button that follows again after the person moved the view by hand.
const GO_ON: &str = "Go on";

/// Hovering an actor's name anywhere in the panel lights it up everywhere: its row, its calls, its grants.
pub(crate) fn link(ui: &Ui, actor: ActorId, response: &Response) {
    let t = Tokens::of_ui(ui);
    let stroke = Stroke::new(t.stroke.medium, t.colors.accent);
    ve_basics::hover_link_outline(ui, ("sw_actors_ui::actor", actor.0), response, stroke, t.radius.s);
}

/// An actor's name, linked to its other places in the panel.
pub(crate) fn name(ui: &mut Ui, actors: &[ActorInfoOwned], actor: ActorId) -> Response {
    let name = text::actor_name(actors, actor);
    let response = ui.strong(name.clone());
    let response = Tip::new(name).text("Hover to see this actor's row, calls and grants").show(response);
    link(ui, actor, &response);
    response
}

/// The title bar's "Stop every agent": disabled, with the reason, while none runs.
pub(crate) fn stop_all(ui: &mut Ui, shown: Option<&Shown>) -> Option<Ask> {
    let running = shown.map_or(0, |s| s.actors.iter().filter(|a| a.kind != ActorKind::Person && !a.stopped).count());
    let why_not = match shown {
        None => Some("The connected agents are not read yet"),
        Some(_) if running == 0 => Some("No agent or tool runs: none is connected, or every one is stopped"),
        Some(_) => None,
    };
    let help = "Stops every connected agent and tool at once: their next calls are refused and their waiting calls \
                withdrawn. Resume each one in its row";
    let response = ui.add(ActionButton::new("Stop every agent", help).danger().disabled_because(why_not));
    response.clicked().then(|| Ask {
        command: Command::Stop(None),
        what: "Stop every agent".to_owned(),
    })
}

/// "Connected": every actor with its kind, how it reaches the session, and its Stop or Resume.
pub(crate) fn connected(ui: &mut Ui, shown: &Shown, asks: &mut Vec<Ask>) {
    ui.section_header("Connected", "Who is in this session now: you, and the agents and tools that joined");
    for actor in &shown.actors {
        ui.push_id(actor.id.0, |ui| ui.horizontal_wrapped(|ui| row(ui, shown, actor, asks)));
    }
}

fn row(ui: &mut Ui, shown: &Shown, actor: &ActorInfoOwned, asks: &mut Vec<Ask>) {
    name(ui, &shown.actors, actor.id);
    ui.badge(text::kind(actor.kind), Tone::Neutral, "What kind of actor: a person, an agent or a tool");
    let client = actor.client.as_ref().map_or(String::new(), |c| format!(", {}", c.as_str()));
    let through = ui.muted_label(format!("through {}{client}", text::face(actor.face)));
    Tip::new("Through")
        .text("How it reaches the session, and the client it named when it joined")
        .show(through);
    if actor.stopped {
        state_stopped(ui, actor, asks);
    } else {
        state_running(ui, actor, asks);
    }
    follow(ui, shown.following.filter(|now| now.actor == actor.id), actor, asks);
}

/// Whether the view follows the actor, as `now` says, and the switch; "Go on" while the person's hand pauses it.
fn follow(ui: &mut Ui, now: Option<Following>, actor: &ActorInfoOwned, asks: &mut Vec<Ask>) {
    let name = sw_panels::shown_name(&actor.name);
    let is_on = now.is_some();
    let help = if is_on {
        format!("Stops following {name}: it moves your view no more")
    } else {
        format!(
            "Follow {name}: it may then move the playhead and the view of this project, with what is selected and heard \
             there, and nothing else. One at a time: following it ends any other"
        )
    };
    let is_person = actor.kind == ActorKind::Person;
    let why_not = is_person.then_some("A person moves the view at any time: only agents and tools are followed");
    let switch = LinkButton::new(FOLLOW).on(is_on).tooltip(help).disabled_because(why_not);
    let switch = ui.add(switch);
    // each row has one: a screen reader tells them apart by the name
    switch.widget_info(|| WidgetInfo::selected(Role::Button, !is_person, is_on, format!("{FOLLOW} {name}")));
    if switch.clicked() {
        let what = if is_on {
            format!("Stop following {name}")
        } else {
            format!("Follow {name}")
        };
        asks.push(Ask { command: Command::Follow(actor.id, !is_on), what });
    }
    if now.is_some_and(|now| now.is_paused) {
        ui.badge(
            "paused",
            Tone::Warn,
            "You moved the playhead or the view by hand, so it moves neither until you go on",
        );
        let help = format!("{name} moves the playhead and the view again");
        if ui.add(ActionButton::new(GO_ON, help)).clicked() {
            asks.push(Ask {
                command: Command::Follow(actor.id, true),
                what: format!("Follow {name} again"),
            });
        }
    }
}

/// A stopped badge and Resume, laid out in the caller's wrapping row.
fn state_stopped(ui: &mut Ui, actor: &ActorInfoOwned, asks: &mut Vec<Ask>) {
    ui.badge("stopped", Tone::Crit, "Every call of this actor is refused until you resume it");
    let resume = ui.button("Resume");
    let resume = Tip::new("Resume").text("Lets its calls through again, as the policy says").show(resume);
    if resume.clicked() {
        let what = format!("Resume {}", sw_panels::shown_name(&actor.name));
        asks.push(Ask { command: Command::Resume(actor.id), what });
    }
}

/// A silenced badge and the button that lets the actor ask again.
fn state_silenced(ui: &mut Ui, actor: &ActorInfoOwned, asks: &mut Vec<Ask>) {
    ui.badge(
        "silenced",
        Tone::Warn,
        "A call of it that would ask you is refused without a question; the others run",
    );
    let again = ui.button("Let it ask");
    let again = Tip::new("Let it ask").text("Its calls that need your answer wait for you again").show(again);
    if again.clicked() {
        let what = format!("Let {} ask", sw_panels::shown_name(&actor.name));
        asks.push(Ask { command: Command::Resume(actor.id), what });
    }
}

/// A running badge, or that it is silenced, and Stop.
fn state_running(ui: &mut Ui, actor: &ActorInfoOwned, asks: &mut Vec<Ask>) {
    if actor.silenced {
        state_silenced(ui, actor, asks);
    } else {
        ui.badge("running", Tone::Good, "Its calls go through as the policy and the grants say");
    }
    let person = actor.kind == ActorKind::Person;
    let help = "Refuses its next calls and withdraws the ones waiting; Resume undoes it";
    let why_not = person.then_some("A person is never stopped: only agents and tools are");
    let stop = ui.add(ActionButton::new("Stop", help).disabled_because(why_not));
    if stop.clicked() {
        asks.push(Ask {
            command: Command::Stop(Some(actor.id)),
            what: format!("Stop {}", sw_panels::shown_name(&actor.name)),
        });
    }
}
