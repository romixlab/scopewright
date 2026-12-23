//! The one question before working agents end with what the person closes (AI-25).

use egui::Ui;
use sw_agent::{Phase, Working};
use ve_theme::{Tip, UiExt as _};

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
}

impl EndQuestion {
    /// Asks about `working`; `None` when nothing works, so there is nothing to ask.
    pub fn new(working: Vec<Working>) -> Option<Self> {
        (!working.is_empty()).then_some(Self { working })
    }

    /// Draws it; the answer once a button was clicked.
    pub fn ui(&self, ui: &mut Ui) -> Option<EndAnswer> {
        ui.label("Agents still work. Closing ends them; their conversations can go on later.");
        for Working { seat, phase } in &self.working {
            let does = if *phase == Phase::Waiting { "waiting for you" } else { "working" };
            ui.label(format!("{}, {does}", seat.name));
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
