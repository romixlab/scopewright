//! The message below a faulty line and the button that asks an agent about it.

use crate::editor::{Agent, Look};
use crate::view::Fault;
use egui::{Label, RichText, Ui};
use sw_agent::TileId;
use ve_theme::{ActionButton, Tip};

/// The button at an error; its menu names the agents when several run.
pub(crate) const ASK: &str = "Ask an agent about this";

/// Why no agent can be asked.
const NO_AGENT: &str = "no agent runs in this project: open an agent tile and start one";

/// One fault in words and the button that asks one of the `agents` about it. Returns which one the person asks.
pub(super) fn message(ui: &mut Ui, fault: &Fault, agents: &[Agent]) -> Option<TileId> {
    let inks = Look::of(ui).inks;
    let (ink, kind) = if fault.is_error {
        (inks.error, "Error")
    } else {
        (inks.warning, "Warning")
    };
    let asked = ask(ui, agents);
    let text = format!("{kind}: {}", sw_panels::shown(&fault.message));
    let label = ui.add(Label::new(RichText::new(&text).color(ink)).truncate());
    Tip::new(kind).text(text.as_str()).show(label);
    asked
}

/// The button that asks an agent, a menu of them when there are several.
fn ask(ui: &mut Ui, agents: &[Agent]) -> Option<TileId> {
    const HELP: &str = "Puts the line and this message at the agent's prompt, marked as data. You send it.";
    if let [] | [_] = agents {
        let why = agents.is_empty().then_some(NO_AGENT);
        let is_asked = ui.add(ActionButton::new(ASK, HELP).disabled_because(why)).clicked();
        return agents.first().filter(|_| is_asked).map(|(tile, _)| *tile);
    }
    // spirit-level: allow(ui-hover-text) the tip below shows on it
    let menu = ui.menu_button(ASK, |ui| {
        let mut asked = None;
        for (tile, name) in agents {
            if ui.add(ActionButton::new(sw_panels::shown(name), HELP)).clicked() {
                asked = Some(*tile);
                ui.close();
            }
        }
        asked
    });
    Tip::new(ASK).text("Several agents run in this project: choose one").show(menu.response);
    menu.inner.flatten()
}
