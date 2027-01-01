//! The form that binds a joint: a number of a track, then its unit, the ratio of the gear, the direction and the zero.
//!
//! A choice is sent at once. A number that is dragged or typed is sent when the person lets go of it, so that one change is one
//! undo.

use crate::model::Ask;
use crate::offers::{OFFERS_MAX, Offer, Offers};
use crate::rows::{Moves, Row, source_text};
use crate::words;
use egui::{DragValue, Response, ScrollArea, Ui};
use sw_api_types::SourceRefOwned;
use sw_poses::bound::{Sort, other_dimension};
use sw_poses_api::{JointBindingOwned, NumberPickOwned, PoseAmount, PoseUnit, Sense};
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};
use ww_api::prelude::MaxLen;
use ww_si::Count;

/// How high the list of the tracks is at most, in points.
const LIST_HEIGHT: f32 = 140.0;
/// The widest range a ratio or a zero is typed in.
const NUMBER_MOST: f64 = 1e9;
/// The least ratio: it is above 0.
const RATIO_LEAST: f64 = 1e-6;

/// The binding of a joint as the person edits it.
#[derive(Debug, Clone, Default)]
pub(crate) struct Draft {
    joint: String,
    /// The binding of the set it was made from.
    of: Option<JointBindingOwned>,
    now: Option<JointBindingOwned>,
    /// It was asked for, and not changed since.
    is_asked: bool,
    /// What the list of the tracks is searched for.
    search: String,
}

/// A binding of `row` to `number` of `source` as a drop or a choice starts it: the unit of the track, no gear, and what it had
/// before where it was bound already.
///
/// # Errors
///
/// Why no track moves this joint.
pub(crate) fn bound_to(row: &Row, (source, number): (SourceRefOwned, NumberPickOwned)) -> Result<JointBindingOwned, &'static str> {
    let unit = match row.moves {
        Moves::Turns => PoseUnit::Degree,
        Moves::Slides => PoseUnit::Millimetre,
        Moves::No(why) => return Err(why),
    };
    if let Some(before) = &row.binding {
        return Ok(JointBindingOwned { source, number, ..before.clone() });
    }
    Ok(JointBindingOwned {
        joint: MaxLen::new(row.name.clone()).ok().ok_or("The name of this joint is longer than a binding holds.")?,
        source,
        number,
        unit: None,
        counts_per_turn: None,
        ratio: 1.0,
        sense: Sense::With,
        zero: PoseAmount { number: 0.0, unit },
    })
}

/// Why `binding` is not sent yet.
pub(crate) fn unfinished(binding: &JointBindingOwned) -> Option<&'static str> {
    let has_counts = binding.counts_per_turn.is_some_and(|counts| counts.get() > 0);
    (binding.unit == Some(PoseUnit::Count) && !has_counts).then_some("Say how many counts make a turn: the unit is taken then.")
}

impl Draft {
    /// Starts from the binding of the set again: for another joint, and where a change was taken, undone, or made elsewhere.
    fn follow(&mut self, row: &Row) {
        if self.joint == row.name && self.of == row.binding {
            return;
        }
        *self = Self {
            joint: row.name.clone(),
            of: row.binding.clone(),
            now: row.binding.clone(),
            is_asked: false,
            search: core::mem::take(&mut self.search),
        };
    }

    /// Draws the form of `row` with the tracks to choose from; what the person asked for.
    pub(crate) fn ui(&mut self, ui: &mut Ui, row: &Row, offers: Option<&Offers>) -> Option<Ask> {
        self.follow(row);
        if let Some(why) = refusal(row) {
            ui.muted_label(why);
            return None;
        }
        if let Some(offer) = self.track(ui, row, offers) {
            return bound_by(row, offer);
        }
        self.numbers(ui, row)
    }

    /// Draws how the number moves the joint, once it is bound; what the person asked for.
    fn numbers(&mut self, ui: &mut Ui, row: &Row) -> Option<Ask> {
        let now = self.now.as_mut()?;
        let before = now.clone();
        let is_settled = numbers(ui, now, row.moves);
        if *now != before {
            self.is_asked = false;
        }
        if let Some(why) = unfinished(now) {
            ve_theme::props::notice(ui, Tone::Warn, why);
        } else if is_settled && !self.is_asked && self.now != self.of {
            self.is_asked = true;
            return self.now.clone().map(Ask::Bind);
        }
        let about = "Takes the track away from this joint: it has no value then. Undo brings it back.";
        ui.add(ActionButton::new("Unbind", about)).clicked().then(|| Ask::Unbind(row.name.clone()))
    }

    /// The track the joint is bound to, and the others; the one chosen.
    fn track(&mut self, ui: &mut Ui, row: &Row, offers: Option<&Offers>) -> Option<Offer> {
        let Some(binding) = &row.binding else {
            ui.muted_label("Choose the number that moves this joint, or drag one here from the timeline.");
            return list(ui, &mut self.search, offers, |offer| unfit(row, offer));
        };
        let shown = source_text(&binding.source, &binding.number);
        Tip::new("Track")
            .value(shown.as_str())
            .text("The number that moves this joint")
            .show(ui.label(&shown));
        let (head, chosen) = ve_basics::fold_rest(ui, ("robot.other tracks", &row.name), "Another track", |ui| {
            list(ui, &mut self.search, offers, |offer| unfit(row, offer))
        });
        Tip::new("Another track").text("Shows the numbers this joint can be bound to instead").show(head);
        chosen.flatten()
    }
}

/// Asks to bind the joint of `row` to the number `offer`.
fn bound_by(row: &Row, offer: Offer) -> Option<Ask> {
    let bound = bound_to(row, (offer.source, offer.number)).ok()?;
    // the unit that the track tells holds: one chosen for the track before would be wrong
    let unit = if offer.unit.is_empty() { bound.unit } else { None };
    Some(Ask::Bind(JointBindingOwned { unit, ..bound }))
}

/// Why the number `offer` does not move the joint of `row`: its track counts in a unit of something else.
pub(crate) fn unfit(row: &Row, offer: &Offer) -> Option<String> {
    let takes = match row.moves {
        Moves::Turns => Sort::Angle,
        Moves::Slides => Sort::Length,
        Moves::No(why) => return Some(why.to_owned()),
    };
    other_dimension(&offer.unit, takes)
}

/// The list of the numbers to choose from, searched for `search`; the one chosen. One that `unfit` tells a reason for is shown
/// and cannot be chosen.
pub(crate) fn list(ui: &mut Ui, search: &mut String, offers: Option<&Offers>, unfit: impl Fn(&Offer) -> Option<String>) -> Option<Offer> {
    let Some(offers) = offers else {
        ui.muted_label("Reading the tracks.");
        return None;
    };
    if offers.list.is_empty() {
        ui.muted_label("No device and no file of this project has a track of numbers.");
        return None;
    }
    ve_theme::props::filter_field(ui, search, "Search the tracks");
    let wanted = search.trim().to_lowercase();
    let found: Vec<&Offer> = offers.list.iter().filter(|offer| offer.name.to_lowercase().contains(&wanted)).collect();
    if found.is_empty() {
        ui.muted_label("No track is called so.");
    }
    let mut chosen = None;
    let height = ui.text_style_height(&egui::TextStyle::Button) + 2.0 * ui.spacing().button_padding.y;
    let area = ScrollArea::vertical().id_salt("robot.tracks").max_height(LIST_HEIGHT);
    area.show_rows(ui, height, found.len(), |ui, seen| {
        for offer in found.get(seen).unwrap_or_default() {
            let why = unfit(offer);
            let entry = ui.add_enabled(why.is_none(), egui::Button::selectable(false, offer.name.as_str()).truncate());
            let tip = Tip::new(offer.name.as_str()).text("Takes this number. Undo takes it back.");
            let entry = tip.off_because(why.as_deref()).show(entry);
            if entry.clicked() {
                chosen = Some((*offer).clone());
            }
        }
    });
    if offers.is_cut {
        let text = format!("Only the first {} numbers are listed. Drag the others from the timeline.", OFFERS_MAX.get());
        ve_theme::props::notice(ui, Tone::Warn, text);
    }
    chosen
}

/// Why no track is bound to the joint of `row` here.
fn refusal(row: &Row) -> Option<String> {
    match (&row.moves, &row.follows, &row.binding) {
        // one the robot lost still has a binding to take away
        (Moves::No(why), _, None) => Some((*why).to_owned()),
        (_, Some(leader), None) => Some(format!("It follows {leader} and needs no track.")),
        _ => None,
    }
}

/// The unit, the gear, the direction and the zero of `binding`; whether no number is being dragged or typed.
pub(crate) fn numbers(ui: &mut Ui, binding: &mut JointBindingOwned, moves: Moves) -> bool {
    let mut is_settled = true;
    let mut field = |ui: &mut Ui, (name, about): (&str, &str), field: DragValue<'_>| {
        ui.horizontal(|ui| {
            let label = ui.label(name);
            let shown = Tip::new(name).text(about).show(ui.add(field)).labelled_by(label.id);
            is_settled &= !is_held(&shown);
        });
    };
    unit(ui, binding, moves);
    if binding.unit == Some(PoseUnit::Count) {
        let mut counts = binding.counts_per_turn.map_or(0, |counts| counts.get());
        field(ui, ("Counts per turn", "How many counts of the encoder make one turn"), DragValue::new(&mut counts));
        binding.counts_per_turn = (counts > 0).then_some(Count::new(counts));
    }
    let about =
        "How many times the motor turns for one turn of the joint, or for one unit of its way: 9 for a gear of 9 to 1, 1 without one";
    let ratio = DragValue::new(&mut binding.ratio).speed(0.05).range(RATIO_LEAST..=NUMBER_MOST).max_decimals(6);
    field(ui, ("Ratio", about), ratio);
    let zero = DragValue::new(&mut binding.zero.number)
        .speed(0.5)
        .range(-NUMBER_MOST..=NUMBER_MOST)
        .max_decimals(4);
    let zero = zero.suffix(format!(" {}", words::unit(binding.zero.unit)));
    field(ui, ("Zero", "The value of the joint where the number is 0"), zero);
    ui.horizontal(|ui| {
        ui.label("Direction");
        for (sense, name, about) in [
            (Sense::With, "With", "The joint grows as the number grows"),
            (Sense::Against, "Against", "The joint shrinks as the number grows: a sign of -1"),
        ] {
            let button = ui.add(egui::Button::selectable(binding.sense == sense, name));
            if Tip::new(name).text(about).show(button).clicked() {
                binding.sense = sense;
            }
        }
    });
    is_settled
}

/// Whether the person has hold of `field`.
pub(crate) fn is_held(field: &Response) -> bool {
    field.dragged() || field.has_focus()
}

/// What the number counts in.
fn unit(ui: &mut Ui, binding: &mut JointBindingOwned, moves: Moves) {
    const OF_TRACK: &str = "as the track says";
    let units: &[(PoseUnit, &str)] = if moves == Moves::Slides { &words::LENGTHS } else { &words::ANGLES };
    let mut chosen = binding.unit;
    ui.horizontal(|ui| {
        ui.label("Unit");
        let shown = chosen.map_or(OF_TRACK, words::unit);
        let list = egui::ComboBox::from_id_salt("robot.unit").selected_text(shown).show_ui(ui, |ui| {
            ui.selectable_value(&mut chosen, None, OF_TRACK);
            for (unit, name) in units {
                ui.selectable_value(&mut chosen, Some(*unit), *name);
            }
        });
        let about = "What the number counts in. Choose one where the track does not say it.";
        Tip::new("Unit").value(shown).text(about).show(list.response);
    });
    if chosen != binding.unit {
        binding.unit = chosen;
        // only counts say how many make a turn
        binding.counts_per_turn = None;
    }
}
