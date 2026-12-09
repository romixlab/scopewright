//! The connected actors with their Stop and Resume, and the one button that stops every agent.

use crate::model::{Command, Shown};
use crate::{Ask, text};
use egui::{Response, Stroke, Ui};
use sw_api::sw_api_types::{ActorId, ActorInfoOwned, ActorKind};
use ve_theme::{Tokens, Tone, UiExt as _};

/// Hovering an actor's name anywhere in the panel lights it up everywhere: its row, its calls, its grants.
pub(crate) fn link(ui: &Ui, actor: ActorId, response: &Response) {
    if ve_basics::hover_link(ui, ("sw_actors_ui::actor", actor.0), response) {
        let t = Tokens::of_ui(ui);
        ui.painter().rect_stroke(
            response.rect.expand(t.stroke.medium),
            t.radius.s,
            Stroke::new(t.stroke.medium, t.colors.accent),
            egui::StrokeKind::Outside,
        );
    }
}

/// An actor's name, linked to its other places in the panel.
pub(crate) fn name(ui: &mut Ui, actors: &[ActorInfoOwned], actor: ActorId) -> Response {
    let response = ui
        .strong(text::actor_name(actors, actor))
        .on_hover_text("Hover to see this actor's row, calls and grants");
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
    let response = ui
        .add_enabled_ui(why_not.is_none(), |ui| {
            ui.danger_button(
                "Stop every agent",
                "Stops every connected agent and tool at once: their next calls are refused and their waiting calls \
                 withdrawn. Resume each one in its row",
            )
        })
        .inner;
    let response = match why_not {
        Some(why) => response.on_disabled_hover_text(why),
        None => response,
    };
    response.clicked().then(|| Ask {
        command: Command::Stop(None),
        what: "Stop every agent".to_owned(),
    })
}

/// "Connected": every actor with its kind, how it reaches the session, and its Stop or Resume.
pub(crate) fn connected(ui: &mut Ui, shown: &Shown, asks: &mut Vec<Ask>) {
    ui.section_header("Connected", "Who is in this session now: you, and the agents and tools that joined");
    for actor in &shown.actors {
        ui.push_id(actor.id.0, |ui| ui.horizontal_wrapped(|ui| row(ui, &shown.actors, actor, asks)));
    }
}

fn row(ui: &mut Ui, actors: &[ActorInfoOwned], actor: &ActorInfoOwned, asks: &mut Vec<Ask>) {
    name(ui, actors, actor.id);
    ui.badge(text::kind(actor.kind), Tone::Neutral, "What kind of actor: a person, an agent or a tool");
    let client = actor.client.as_ref().map_or(String::new(), |c| format!(", {}", c.as_str()));
    ui.muted_label(format!("through {}{client}", text::face(actor.face)))
        .on_hover_text("How it reaches the session, and the client it named when it joined");
    if actor.stopped {
        state_stopped(ui, actor, asks);
    } else {
        state_running(ui, actor, asks);
    }
}

/// A stopped badge and Resume, laid out in the caller's wrapping row.
fn state_stopped(ui: &mut Ui, actor: &ActorInfoOwned, asks: &mut Vec<Ask>) {
    ui.badge("stopped", Tone::Crit, "Every call of this actor is refused until you resume it");
    if ui.button("Resume").on_hover_text("Lets its calls through again, as the policy says").clicked() {
        let what = format!("Resume {}", actor.name.as_str());
        asks.push(Ask { command: Command::Resume(actor.id), what });
    }
}

fn state_running(ui: &mut Ui, actor: &ActorInfoOwned, asks: &mut Vec<Ask>) {
    ui.badge("running", Tone::Good, "Its calls go through as the policy and the grants say");
    let person = actor.kind == ActorKind::Person;
    let stop = ui
        .add_enabled(!person, egui::Button::new("Stop"))
        .on_hover_text("Refuses its next calls and withdraws the ones waiting; Resume undoes it")
        .on_disabled_hover_text("A person is never stopped: only agents and tools are");
    if stop.clicked() {
        asks.push(Ask {
            command: Command::Stop(Some(actor.id)),
            what: format!("Stop {}", actor.name.as_str()),
        });
    }
}
