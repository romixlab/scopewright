//! The form of a joint's setpoint (FILE-35): a second track that tells where the joint is meant to be, and how its number counts.
//!
//! It is sent as the form of the binding is: a choice at once, a number when the person lets go of it.

use crate::binding::{list, numbers, unfinished, unfit};
use crate::joints::Shown;
use crate::model::Ask;
use crate::offers;
use crate::rows::{Moves, Row, source_text};
use egui::{Id, Ui};
use sw_fields_ui as field;
use sw_poses::bound::scale_of;
use sw_poses_api::{JointBindingOwned, JointScale, SetpointOwned};
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};

/// The setpoint of a joint as the person edits it.
#[derive(Debug, Clone, Default)]
pub(crate) struct Draft {
    joint: String,
    /// The setpoint of the set it was made from.
    of: Option<SetpointOwned>,
    now: Option<SetpointOwned>,
    /// It was asked for, and not changed since.
    is_asked: bool,
    /// What the list of the tracks is searched for.
    search: String,
}

/// The setpoint of the joint of `binding` at `offer`'s number, counted as `before` had it; as the measured one without it.
fn told_by(binding: &JointBindingOwned, before: Option<&SetpointOwned>, offer: offers::Named) -> SetpointOwned {
    let (source, number) = offer;
    SetpointOwned {
        joint: binding.joint.clone(),
        source,
        number,
        scale: before.and_then(|before| before.scale),
    }
}

impl Draft {
    /// Starts from the setpoint of the set again: for another joint, and where a change was taken, undone, or made elsewhere.
    fn follow(&mut self, row: &Row) {
        if self.joint == row.name && self.of == row.setpoint {
            return;
        }
        *self = Self {
            joint: row.name.clone(),
            of: row.setpoint.clone(),
            now: row.setpoint.clone(),
            is_asked: false,
            search: core::mem::take(&mut self.search),
        };
    }

    /// Draws the form of `row`; what the person asked for.
    pub(crate) fn ui(&mut self, ui: &mut Ui, row: &Row, shown: &Shown<'_>) -> Option<Ask> {
        self.follow(row);
        // a joint that another one leads, or that no number moves, has no setpoint of its own
        if matches!(row.moves, Moves::No(_)) || (row.binding.is_none() && row.follows.is_some()) {
            return None;
        }
        let Some(binding) = &row.binding else {
            ui.muted_label("It can have a setpoint once a track moves it.");
            return None;
        };
        let form = ui.push_id("robot.setpoint", |ui| self.form(ui, (row, binding), shown));
        let at = form.response.rect.with_max_x(ui.max_rect().right());
        form.inner.or_else(|| dropped(ui, at, (row, binding), shown))
    }

    fn form(&mut self, ui: &mut Ui, (row, binding): (&Row, &JointBindingOwned), shown: &Shown<'_>) -> Option<Ask> {
        let (said, other) = match &row.setpoint {
            Some(setpoint) => (format!("Setpoint: {}", source_text(&setpoint.source, &setpoint.number)), "Another setpoint"),
            None => ("Setpoint: none".to_owned(), "Choose a setpoint"),
        };
        Tip::new("Setpoint")
            .text(
                "The number that tells where this joint is meant to be. The view shows it as a second robot, and how far the joint is off.",
            )
            .show(ui.label(said));
        let (head, chosen) = ve_basics::fold_rest(ui, ("robot.setpoints", &row.name), other, |ui| {
            list(ui, &mut self.search, shown.offers, |offer| unfit(row, offer))
        });
        Tip::new(other)
            .text("Shows the numbers that can be the setpoint of this joint. One can be dragged here from the timeline too.")
            .show(head);
        if let Some(offer) = chosen.flatten() {
            return Some(Ask::Setpoint(told_by(binding, row.setpoint.as_ref(), (offer.source, offer.number))));
        }
        let asked = self.scale(ui, (row, binding));
        row.setpoint.as_ref()?;
        let about = "Takes the setpoint away from this joint. Undo brings it back.";
        let removed = ui.add(ActionButton::new("Remove setpoint", about)).clicked();
        asked.or_else(|| removed.then(|| Ask::NoSetpoint(row.name.clone())))
    }

    /// How the number of the setpoint counts: as the measured one, or in its own way.
    fn scale(&mut self, ui: &mut Ui, (row, binding): (&Row, &JointBindingOwned)) -> Option<Ask> {
        let now = self.now.as_mut()?;
        let before = now.scale;
        ui.horizontal_wrapped(|ui| {
            ui.label("It counts");
            for (is_own, name, about) in [
                (
                    false,
                    "as measured",
                    "The unit, the ratio, the direction and the zero are those of the measured number",
                ),
                (true, "its own way", "It has a unit, a ratio, a direction and a zero of its own"),
            ] {
                let button = ui.add(egui::Button::selectable(now.scale.is_some() == is_own, name));
                if Tip::new(name).text(about).show(button).clicked() {
                    now.scale = is_own.then(|| now.scale.unwrap_or_else(|| scale_of(binding)));
                }
            }
        });
        let mut is_settled = true;
        if let Some(scale) = &mut now.scale {
            let mut own = counted(binding, *scale);
            is_settled = numbers(ui, &mut own, row.moves);
            *scale = scale_of(&own);
            if let Some(why) = unfinished(&own) {
                ve_theme::props::notice(ui, Tone::Warn, why);
                is_settled = false;
            }
        }
        if now.scale != before {
            self.is_asked = false;
        }
        if !is_settled || self.is_asked || self.now == self.of {
            return None;
        }
        self.is_asked = true;
        self.now.clone().map(Ask::Setpoint)
    }
}

/// `binding` with its number counted as `scale` says.
fn counted(binding: &JointBindingOwned, scale: JointScale) -> JointBindingOwned {
    JointBindingOwned {
        unit: scale.unit,
        counts_per_turn: scale.counts_per_turn,
        ratio: scale.ratio,
        sense: scale.sense,
        zero: scale.zero,
        ..binding.clone()
    }
}

/// The setpoint a field makes that is dropped `at` the form.
fn dropped(ui: &Ui, at: egui::Rect, (row, binding): (&Row, &JointBindingOwned), shown: &Shown<'_>) -> Option<Ask> {
    let over = field::dragged(ui.ctx())?;
    let to = offers::of_field(shown.commands, &over);
    let does = format!("Is the setpoint of {}", row.name);
    let takes = to.as_ref().map(|_| ()).map_err(|why| *why);
    field::offer(ui, Id::unique(("robot.drop setpoint", shown.set, &row.name)), at, (&does, takes))?;
    let offer = to.ok()?;
    Some(Ask::Setpoint(told_by(binding, row.setpoint.as_ref(), offer)))
}
