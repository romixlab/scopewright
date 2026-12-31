//! What the wizard found: the candidates, the chosen one as a table, and what else changed.

use super::Done;
use super::ghost::Proposed;
use crate::rows::source_text;
use crate::words::{number, sure, with_unit};
use egui::{Grid, Ui};
use std::sync::Arc;
use sw_commands::Posed;
use sw_poses_api::{MoveFoundOwned, OtherWhy, PoseUnit, ProposalOwned, Sense, Sure};
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};

/// Draws `found` with the proposal that is chosen; what the person ended the wizard with.
pub(super) fn ui(ui: &mut Ui, found: &MoveFoundOwned, proposed: &mut Option<Proposed>, posed: &Arc<Posed>) -> Option<Done> {
    let looked = format!("Numbers looked at: {}", found.looked_at.get());
    let about = "The numbers that devices of this project recorded in the time of the move";
    if found.proposals.is_empty() {
        nothing(ui, found);
    } else {
        candidates(ui, found, proposed, posed);
    }
    let chosen = proposed.as_ref().and_then(|proposed| Some((proposed, found.proposals.get(proposed.nth)?)));
    let mut done = None;
    if let Some((proposed, chosen)) = chosen {
        table(ui, chosen);
        doubts(ui, chosen);
        ui.muted_label(if proposed.is_at_playhead() {
            "The ghost is the robot at the playhead with this binding."
        } else {
            "The ghost is the robot with this binding where the joint was farthest."
        });
        let take = ActionButton::new("Take it", "Binds the joint like this. One undo takes it back.");
        if ui.add(take.primary()).clicked() {
            done = Some(Done::Take(chosen.binding.clone()));
        }
    }
    others(ui, found);
    Tip::new("Numbers looked at").text(about).show(ui.muted_label(&looked));
    if found.is_cut {
        ve_theme::props::notice(ui, Tone::Warn, "The project has more numbers than one search looks at: some were left out.");
    }
    done
}

/// Why there is no candidate.
fn nothing(ui: &mut Ui, found: &MoveFoundOwned) {
    if found.looked_at.get() == 0 {
        ve_theme::props::notice(ui, Tone::Warn, "No number was recorded in this time. Record while you move the joint.");
        return;
    }
    ve_theme::props::notice(ui, Tone::Warn, "Nothing moved");
    ui.muted_label(
        "No number went there and back with the joint: there is only noise. Move it farther, or check that its device is recorded.",
    );
}

/// The numbers that moved, one to choose where there are several.
fn candidates(ui: &mut Ui, found: &MoveFoundOwned, proposed: &mut Option<Proposed>, posed: &Arc<Posed>) {
    if found.proposals.len() == 1 {
        return;
    }
    ui.label(format!("{} numbers moved with the joint. Choose one:", found.proposals.len()));
    for (nth, one) in found.proposals.iter().enumerate() {
        let name = source_text(&one.binding.source, &one.binding.number);
        let is_chosen = proposed.as_ref().is_some_and(|proposed| proposed.nth == nth);
        let button = ui.add(egui::Button::selectable(is_chosen, name.as_str()));
        let about = "Went there and back with the joint. A click shows its proposal and its ghost.";
        if Tip::new(name.as_str()).text(about).show(button).clicked() && !is_chosen {
            *proposed = Proposed::new(posed, nth, one);
        }
    }
    let left_out = found.left_out.get();
    if left_out > 0 {
        let text = format!("{left_out} numbers that fit worse are left out. Move the joint alone, and farther.");
        ve_theme::props::notice(ui, Tone::Warn, text);
    }
}

/// The proposal, a line for each part of the binding.
fn table(ui: &mut Ui, chosen: &ProposalOwned) {
    let binding = &chosen.binding;
    let mut ratio = number(binding.ratio);
    if !chosen.other_ratios.is_empty() {
        let others: Vec<String> = chosen.other_ratios.iter().map(|other| number(*other)).collect();
        ratio = format!("{ratio}, or {}", others.join(", "));
    }
    let sign = if binding.sense == Sense::Against { "-1" } else { "+1" };
    let mut lines = vec![
        ("Joint", sw_panels::shown(binding.joint.as_str()), "The joint that was moved"),
        (
            "Track",
            source_text(&binding.source, &binding.number),
            "The number that went there and back with it",
        ),
        ("Sign", sign.to_owned(), "+1: the joint grows as the number grows. -1: it shrinks."),
        ("Ratio", ratio, "Turns of the motor for one of the joint"),
        (
            "Zero",
            with_unit(binding.zero.number, binding.zero.unit),
            "The value of the joint where the number is 0",
        ),
        (
            "Measured",
            format!("ratio {}, from {} to {}", number(chosen.measured_ratio), number(chosen.from), number(chosen.to)),
            "The ratio as the move gives it, and the number before the move and farthest from there",
        ),
        (
            "How sure",
            sure(chosen.sure).to_owned(),
            "How well one track, one unit and one common gear explain the move",
        ),
    ];
    if let Some(unit) = binding.unit {
        let counts = binding.counts_per_turn.map(|counts| format!(", {} for a turn", counts.get()));
        let unit = if unit == PoseUnit::Degree {
            "degrees"
        } else {
            crate::words::unit(unit)
        };
        let text = format!("{unit}{}", counts.unwrap_or_default());
        lines.insert(3, ("Unit", text, "What the number counts in, as the track does not say it"));
    }
    Grid::new("robot.proposal").num_columns(2).show(ui, |ui| {
        for (name, value, about) in &lines {
            ui.muted_label(*name);
            Tip::new(*name).value(value.as_str()).text(*about).show(ui.label(value));
            ui.end_row();
        }
    });
}

/// What makes the proposal less sure.
fn doubts(ui: &mut Ui, chosen: &ProposalOwned) {
    let mut doubts = Vec::new();
    if chosen.is_unit_guessed {
        doubts.push("The track says no unit, so the unit is a guess.".to_owned());
    }
    if chosen.are_counts_guessed {
        doubts.push(
            "Nobody said how many counts make a turn. The joint moves right, but encoder and gear may share it otherwise.".to_owned(),
        );
    }
    if let Some(joint) = &chosen.bound_to {
        doubts.push(format!("This number moves {} already.", sw_panels::shown(joint.as_str())));
    }
    if chosen.sure == Sure::Guess && !chosen.is_unit_guessed {
        doubts.push("No common gear fits. Move the joint by a measured angle to be surer.".to_owned());
    }
    for doubt in doubts {
        ve_theme::props::notice(ui, Tone::Warn, doubt);
    }
}

/// The numbers that changed in another way, under a fold.
fn others(ui: &mut Ui, found: &MoveFoundOwned) {
    if found.others.is_empty() {
        return;
    }
    let all = u32::try_from(found.others.len()).unwrap_or(u32::MAX).saturating_add(found.others_left_out.get());
    let (head, _) = ve_basics::fold_rest(ui, "robot.others", format!("Changed in another way: {all}"), |ui| {
        for other in found.others.iter() {
            let why = match other.why {
                OtherWhy::BothWays => "went to both sides, as a speed or a force does",
                OtherWhy::StayedAway => "did not come back",
                OtherWhy::OtherUnit => "its unit is not one of this joint",
                OtherWhy::Unknown(_) => "for a reason of a later version",
            };
            ui.muted_label(format!("{}: {why}", source_text(&other.source, &other.number)));
        }
        if found.others_left_out.get() > 0 {
            ui.muted_label("The answer holds no more than these.");
        }
    });
    Tip::new("Changed in another way")
        .text("Numbers that changed during the move, and not as the position of this joint does. A click lists them.")
        .show(head);
}
