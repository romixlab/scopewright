//! What stands under the text of a program that ended: how it ended, Start again and Resume (AI-25).

use crate::area::Outcome;
use egui::Ui;
use sw_agent::Preset;
use ve_theme::{Tip, Tone, UiExt as _};

/// What the person chose after the end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum After {
    /// The same program with a new conversation.
    Again,
    /// The same program with the conversation it had.
    Resume,
    /// Back to the presets.
    Presets,
}

/// A plain button `name`, whose card says what a click `does`; whether it was clicked.
fn tipped(ui: &mut Ui, name: &str, does: &str) -> bool {
    let button = ui.button(name);
    let clicked = button.clicked();
    Tip::new(name).text(does).show(button);
    clicked
}

/// Draws the line for `preset`, which ended as `outcome` says or did not run since the project was opened (`None`).
pub(crate) fn ui(ui: &mut Ui, preset: Preset, outcome: Option<&Outcome>) -> Option<After> {
    let mut chosen = None;
    ui.horizontal_wrapped(|ui| {
        let (tone, text) = match outcome {
            Some(outcome) if outcome.is_good => (Tone::Neutral, format!("{} {}", preset.name(), outcome.text)),
            Some(outcome) => (Tone::Warn, format!("{} {}", preset.name(), outcome.text)),
            None => (Tone::Neutral, format!("{} is not running", preset.name())),
        };
        ui.badge(text, tone, "The program of this tile; its text stays until another one starts");
        // TODO(AI-25): Resume off with the reason where the preset or this PC knows no conversation.
        if preset.is_connected() && ui.primary_button("Resume", "Goes on with the conversation it had").clicked() {
            chosen = Some(After::Resume);
        }
        if tipped(ui, "Start again", "Starts the same program with a new conversation") {
            chosen = Some(After::Again);
        }
        if tipped(ui, "Another program", "Shows the programs to choose from") {
            chosen = Some(After::Presets);
        }
    });
    chosen
}
