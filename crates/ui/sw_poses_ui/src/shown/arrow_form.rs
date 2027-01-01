//! The form of the arrows (FILE-37): each with its place, its lanes and its unit, a new one, and how long all are drawn.

use crate::binding::{is_held, list};
use crate::model::Beside;
use crate::rows::{Moves, source_text};
use crate::shown::aim::{AXES, Taken, with_lane};
use crate::shown::arrows::{name_of, place_name, state_text};
use crate::shown::draft::Draft;
use crate::shown::{Near, dropped};
use egui::{DragValue, RichText, Ui};
use sw_poses::moment::Moment;
use sw_poses::shown::is_torque;
use sw_poses_api::{ArrowBindingOwned, ArrowPlaceOwned, ArrowScale, ArrowShows, PoseLength, Sense, TurnAxis};
use ve_theme::{ActionButton, Tip, UiExt as _};
use ww_api::prelude::MaxLen;

/// The longest arrow of 1 N that is typed, in millimetres.
const LONGEST: f64 = 1e6;
/// The shortest.
const SHORTEST: f64 = 1e-6;
/// The units a force is chosen from; an empty one is that of the track.
const FORCES: [&str; 4] = ["", "mN", "N", "kN"];
const TORQUES: [&str; 4] = ["", "mNm", "Nm", "kNm"];

/// The form as it was drawn last.
#[derive(Default)]
pub(crate) struct ArrowForm {
    /// The place chosen for a new arrow.
    place: Option<ArrowPlaceOwned>,
    /// The new one is a torque.
    is_torque: bool,
    /// What the tracks are searched for.
    search: String,
    scale: Draft<ArrowScale>,
}

impl ArrowForm {
    pub(crate) fn ui(&mut self, ui: &mut Ui, near: &Near<'_>) -> Option<Beside> {
        let mut asked = None;
        for (nth, arrow) in near.set.arrows.iter().enumerate() {
            asked = asked.or(ui.push_id(("robot.arrow", nth), |ui| one(ui, (nth, arrow), near)).inner);
        }
        let (head, new) = ve_basics::fold_rest(ui, "robot.new arrow", "New arrow", |ui| self.new_one(ui, near));
        Tip::new("New arrow")
            .text("Draws a force or a torque of a track as an arrow. A number dragged on a part of the robot does it too.")
            .show(head);
        asked.or(new.flatten()).or_else(|| self.scale(ui, near))
    }

    /// Where a new arrow stands, what it is, and the number it shows first.
    fn new_one(&mut self, ui: &mut Ui, near: &Near<'_>) -> Option<Beside> {
        ui.horizontal_wrapped(|ui| {
            for (is_torque, name, about) in [
                (false, "Force", "A straight arrow at a part or a joint, of one to three numbers"),
                (true, "Torque", "A turned arrow about the axis of a joint, of one number"),
            ] {
                let button = ui.add(egui::Button::selectable(self.is_torque == is_torque, name));
                if Tip::new(name).text(about).show(button).clicked() {
                    self.is_torque = is_torque;
                }
            }
        });
        let places = places(near, self.is_torque);
        self.place.take_if(|place| !places.contains(place));
        let chosen = self.place.as_ref().map_or_else(|| "choose where it stands".to_owned(), place_text);
        let off = places
            .is_empty()
            .then_some("no joint of this robot moves, and a torque goes about the axis of one.");
        let menu = ui.add_enabled_ui(off.is_none(), |ui| {
            egui::ComboBox::from_id_salt("robot.arrow place").selected_text(&chosen).show_ui(ui, |ui| {
                for place in places {
                    let text = place_text(&place);
                    ui.selectable_value(&mut self.place, Some(place), text);
                }
            })
        });
        Tip::new("Place")
            .value(chosen.as_str())
            .text("The part or the joint the arrow stands at. It moves and turns with it.")
            .off_because(off)
            .show(menu.inner.response);
        let place = self.place.clone()?;
        let offer = list(ui, &mut self.search, near.offers, |_| None)?;
        let shows = if self.is_torque { ArrowShows::Torque } else { ArrowShows::Force };
        let number = Taken {
            name: offer.name,
            unit: offer.unit,
            of: (offer.source, offer.number),
        };
        with_lane(near.set, (place, shows), &number).ok().map(Beside::Arrow)
    }

    /// How long 1 N and 1 Nm are drawn.
    fn scale(&mut self, ui: &mut Ui, near: &Near<'_>) -> Option<Beside> {
        let now = self.scale.follow(&near.set.arrow_scale);
        let mut is_settled = true;
        for (name, about, length) in [
            ("Length of 1 N", "How long an arrow of 1 N is drawn beside the robot", &mut now.force),
            (
                "Radius of 1 Nm",
                "How large the turned arrow of 1 Nm is drawn, from the axis to the arrow",
                &mut now.torque,
            ),
        ] {
            let mut millimetres = length.get() * 1_000.0;
            ui.horizontal(|ui| {
                let label = ui.label(name);
                let speed = (millimetres * 0.01).max(SHORTEST);
                let field = DragValue::new(&mut millimetres)
                    .speed(speed)
                    .range(SHORTEST..=LONGEST)
                    .max_decimals(6)
                    .suffix(" mm");
                let field = Tip::new(name).text(about).show(ui.add(field)).labelled_by(label.id);
                is_settled &= !is_held(&field);
                if field.changed() {
                    *length = PoseLength::bounded(millimetres / 1_000.0);
                }
            });
        }
        self.scale.settled(is_settled).map(Beside::ArrowScale)
    }
}

/// The places a new arrow can stand at: a torque only at a joint that moves about or along an axis.
fn places(near: &Near<'_>, is_torque: bool) -> Vec<ArrowPlaceOwned> {
    let moving = near.rows.iter().filter(|row| !matches!(row.moves, Moves::No(_)));
    let joints = moving.filter_map(|row| MaxLen::new(row.name.clone()).ok().map(ArrowPlaceOwned::Joint));
    let parts = near.robot.parts().iter().filter(|_| !is_torque).filter_map(|part| part.name.clone());
    let parts = parts.filter_map(|name| MaxLen::new(name).ok().map(ArrowPlaceOwned::Part));
    parts.chain(joints).collect()
}

fn place_text(place: &ArrowPlaceOwned) -> String {
    let name = sw_panels::shown(place_name(place));
    match place {
        ArrowPlaceOwned::Joint(_) => format!("joint {name}"),
        ArrowPlaceOwned::Part(_) => format!("part {name}"),
        ArrowPlaceOwned::Unknown(_) => name,
    }
}

/// One arrow with what can be changed of it.
fn one(ui: &mut Ui, (nth, arrow): (usize, &ArrowBindingOwned), near: &Near<'_>) -> Option<Beside> {
    let mut now = arrow.clone();
    let shown = ui.vertical(|ui| {
        let removed = head(ui, arrow, near.moment);
        if !is_torque(arrow.shows) {
            frame(ui, &mut now.shows);
        }
        unit(ui, &mut now);
        lanes(ui, &mut now, is_at_joint(arrow));
        removed
    });
    ui.separator();
    if shown.inner {
        return Some(Beside::NoArrow(arrow.place.clone(), arrow.shows));
    }
    if now != *arrow {
        return Some(Beside::Arrow(now));
    }
    let at = shown.response.rect.with_max_x(ui.max_rect().right());
    let takes = |number: &Taken| with_lane(near.set, (arrow.place.clone(), arrow.shows), number).map(Beside::Arrow);
    let does = format!("Is a number of the {}", name_of(&arrow.place, arrow.shows));
    dropped(ui, (("robot.drop arrow", nth), at), near, (&does, &takes))
}

/// Whether the arrow stands at a joint, whose own axis it can be along.
const fn is_at_joint(arrow: &ArrowBindingOwned) -> bool {
    matches!(arrow.place, ArrowPlaceOwned::Joint(_))
}

/// The name of the arrow and its value; whether it is to be removed.
fn head(ui: &mut Ui, arrow: &ArrowBindingOwned, moment: Option<&Moment>) -> bool {
    ui.horizontal_wrapped(|ui| {
        let name = name_of(&arrow.place, arrow.shows);
        ui.label(RichText::new(&name).strong());
        let own = moment.into_iter().flat_map(Moment::arrows);
        let state = own
            .filter(|own| own.place == arrow.place && is_torque(own.shows) == is_torque(arrow.shows))
            .map(|own| state_text(&own.state))
            .next();
        match state {
            Some(Ok(value)) => {
                let about = "At the playhead. A force is the length of its arrow, a torque below 0 turns clockwise.";
                Tip::new(name.as_str()).value(value.as_str()).text(about).show(ui.label(&value));
            }
            Some(Err(why)) => {
                let text = format!("no value: {why}");
                Tip::new("No value").text("Nothing is drawn. It is not 0.").show(ui.muted_label(&text));
            }
            None => {}
        }
        ui.add(ActionButton::new("Remove arrow", "Takes this arrow away. Undo brings it back.")).clicked()
    })
    .inner
}

/// Whether the axes turn with the robot.
fn frame(ui: &mut Ui, shows: &mut ArrowShows) {
    ui.horizontal(|ui| {
        ui.label("Axes");
        for (own, name, about) in [
            (
                ArrowShows::Force,
                "of the part",
                "x, y and z are those of the part and turn with it, as of a sensor on it",
            ),
            (ArrowShows::ForceInWorld, "of the world", "x, y and z stay where they are however the robot turns"),
        ] {
            let button = ui.add(egui::Button::selectable(*shows == own, name));
            if Tip::new(name).text(about).show(button).clicked() {
                *shows = own;
            }
        }
    });
}

/// What the numbers count in.
fn unit(ui: &mut Ui, arrow: &mut ArrowBindingOwned) {
    const OF_TRACK: &str = "as the track says";
    let units = if is_torque(arrow.shows) { TORQUES } else { FORCES };
    let shown = if arrow.unit.is_empty() { OF_TRACK } else { arrow.unit.as_str() }.to_owned();
    ui.horizontal(|ui| {
        ui.label("Unit");
        let list = egui::ComboBox::from_id_salt("robot.arrow unit").selected_text(&shown).show_ui(ui, |ui| {
            for unit in units {
                let name = if unit.is_empty() { OF_TRACK } else { unit };
                if ui.selectable_label(arrow.unit.as_str() == unit, name).clicked()
                    && let Ok(unit) = MaxLen::new(unit.to_owned())
                {
                    arrow.unit = unit;
                }
            }
        });
        let about = "What the numbers count in where their track does not say it. The unit of a track holds before this one.";
        Tip::new("Unit").value(shown.as_str()).text(about).show(list.response);
    });
}

/// The numbers of an arrow: the axis, the track and the direction of each.
fn lanes(ui: &mut Ui, arrow: &mut ArrowBindingOwned, is_at_joint: bool) {
    let is_force = !is_torque(arrow.shows);
    let axes: Vec<Option<TurnAxis>> = arrow.lanes.iter().map(|lane| lane.axis).collect();
    let mut removed = None;
    for (nth, lane) in arrow.lanes.iter_mut().enumerate() {
        ui.push_id(nth, |ui| {
            ui.horizontal_wrapped(|ui| {
                if is_force {
                    lane.axis = axis(ui, (lane.axis, &axes), is_at_joint);
                }
                let name = source_text(&lane.source, &lane.number);
                Tip::new("Track").value(name.as_str()).text("The number along this axis").show(ui.label(&name));
                let is_against = lane.sense == Sense::Against;
                let button = ui.add(egui::Button::selectable(is_against, "other way"));
                let about = "Counts the number against the axis: a sign of -1";
                if Tip::new("Other way").text(about).show(button).clicked() {
                    lane.sense = if is_against { Sense::With } else { Sense::Against };
                }
                if is_force {
                    let only = (axes.len() == 1).then_some("It is the only number of this arrow: remove the arrow instead");
                    let about = "Takes this number out of the arrow. Undo brings it back.";
                    if ui.add(ActionButton::new("Take out", about).disabled_because(only)).clicked() {
                        removed = Some(nth);
                    }
                }
            });
        });
    }
    if let Some(nth) = removed {
        arrow.lanes.remove(nth);
    }
}

/// The axis of a lane, to choose from; those of the other lanes are off.
fn axis(ui: &mut Ui, (now, taken): (Option<TurnAxis>, &[Option<TurnAxis>]), is_at_joint: bool) -> Option<TurnAxis> {
    let mut chosen = now;
    let own = [(None, "joint")].into_iter().filter(|_| is_at_joint);
    for (axis, name) in own.chain(AXES.map(|(axis, name)| (Some(axis), name))) {
        let off = (axis != now && taken.contains(&axis)).then_some("another number of this arrow is along it.");
        let button = ui.add_enabled(off.is_none(), egui::Button::selectable(axis == now, name));
        let about = if axis.is_none() {
            "Along the axis of the joint"
        } else {
            "The axis this number is along"
        };
        if Tip::new(name).text(about).off_because(off).show(button).clicked() {
            chosen = axis;
        }
    }
    chosen
}
