//! The one question before working agents end with what the person closes (AI-25).

use egui::{Context, Id, Modal, Ui};
use sw_agent::{Phase, Working};
use ve_theme::{Tip, Tokens, UiExt as _};

/// The question's width in points.
const WIDTH: f32 = 380.0;

/// The person's answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndAnswer {
    /// The agents end and what was closed closes.
    End,
    /// Everything stays open.
    Stay,
}

/// The question about the agents of a tile, a project, a window or the app.
#[derive(Debug, Clone)]
pub struct EndQuestion {
    working: Vec<Working>,
    /// The scripts that run and stop with them, by name.
    scripts: Vec<String>,
}

impl EndQuestion {
    /// Asks about `working`; `None` when nothing works, so there is nothing to ask.
    pub fn new(working: Vec<Working>) -> Option<Self> {
        (!working.is_empty()).then_some(Self { working, scripts: Vec::new() })
    }

    /// Names `scripts` too, which run and stop with what closes.
    #[must_use]
    pub fn and_scripts(self, scripts: Vec<String>) -> Self {
        Self { scripts, ..self }
    }

    /// Asks over the window of `ctx` before `what` closes, such as "the project"; the answer once given. Esc and a click
    /// beside it keep everything open. Call it once per frame until it answers.
    pub fn modal(&self, ctx: &Context, what: &str) -> Option<EndAnswer> {
        let shown = Modal::new(Id::unique(("sw_agent_ui_end", what))).show(ctx, |ui| {
            ui.set_width(WIDTH);
            ui.heading(format!("End the agents and close {what}?"));
            ui.add_space(Tokens::of_ui(ui).space.m);
            self.ui(ui)
        });
        let left = shown.should_close().then_some(EndAnswer::Stay);
        shown.inner.or(left)
    }

    /// Draws it; the answer once a button was clicked.
    pub fn ui(&self, ui: &mut Ui) -> Option<EndAnswer> {
        ui.label("Agents still work. Closing ends them; their conversations can go on later.");
        for Working { seat, phase } in &self.working {
            let does = if *phase == Phase::Waiting { "waiting for you" } else { "working" };
            ui.label(format!("{}, {does}", sw_panels::shown_name(&seat.name)));
        }
        if !self.scripts.is_empty() {
            ui.label(format!("Closing stops the running scripts too: {}.", self.scripts.join(", ")));
        }
        ui.horizontal(|ui| {
            let end = ui.danger_button("End them and close", "Asks each program to end, and ends it after 3 s");
            let stay = ui.button("Keep open");
            let stays = stay.clicked();
            Tip::new("Keep open").text("Nothing closes and the agents go on").show(stay);
            end.clicked().then_some(EndAnswer::End).or_else(|| stays.then_some(EndAnswer::Stay))
        })
        .inner
    }
}

#[cfg(test)]
mod tests {
    use super::EndQuestion;

    #[test]
    fn nothing_is_asked_when_nothing_works() {
        assert!(EndQuestion::new(Vec::new()).is_none());
    }
}
