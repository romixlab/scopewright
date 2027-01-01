//! The arrows of force and torque as they are drawn and told in the legend (FILE-37).

use crate::guides::Line;
use crate::legend::swatch;
use crate::scene::{Built, square};
use crate::words;
use egui::{Color32, Ui};
use sw_poses::moment::Moment;
use sw_poses::shown::{is_torque, unit_of};
use sw_poses_api::{ArrowAtOwned, ArrowPlaceOwned, ArrowScale, ArrowShows, ArrowStateOwned, ArrowValue, PoseLength, PoseSetOwned};
use ve_theme::{Tip, Tokens, UiExt as _};
use ve_view3d::{Mark, Part};

/// How much of an arrow with an old value is seen, from 0 to 1.
const OLD: f32 = 0.4;

/// The colours of a force and of a torque.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Inks {
    force: Color32,
    torque: Color32,
}

impl Inks {
    pub(crate) const fn of(tokens: &Tokens) -> Self {
        let [_, _, _, torque, force] = tokens.colors.cat;
        Self { force, torque }
    }

    fn ink(self, shows: ArrowShows) -> Color32 {
        if is_torque(shows) { self.torque } else { self.force }
    }
}

/// The joint or the part an arrow stands at.
pub(crate) fn place_name(place: &ArrowPlaceOwned) -> &str {
    match place {
        ArrowPlaceOwned::Joint(name) | ArrowPlaceOwned::Part(name) => name.as_str(),
        ArrowPlaceOwned::Unknown(_) => "a place of a later version",
    }
}

/// What an arrow is called: "force at hand".
pub(crate) fn name_of(place: &ArrowPlaceOwned, shows: ArrowShows) -> String {
    let what = if is_torque(shows) { "torque" } else { "force" };
    format!("{what} at {}", sw_panels::shown(place_name(place)))
}

/// The value of an arrow with its unit and its age where it is old, or why it has none.
pub(crate) fn state_text(state: &ArrowStateOwned) -> Result<String, String> {
    match state {
        ArrowStateOwned::Held { value, taken, .. } => {
            let value = match value {
                ArrowValue::Force(force) => words::brief(force.get(), unit_of(ArrowShows::Force)),
                ArrowValue::Torque(torque) => words::brief(torque.get(), unit_of(ArrowShows::Torque)),
                ArrowValue::Unknown(_) => return Err("it is of a later version".to_owned()),
            };
            Ok(words::stale(taken.age).map_or_else(|| value.clone(), |age| format!("{value}, {age}")))
        }
        ArrowStateOwned::NoValue { why } => Err(words::why(*why).to_owned()),
        ArrowStateOwned::NoPlace { joint } => Err(format!("nobody knows where it is: {} has no value", sw_panels::shown(joint.as_str()))),
        ArrowStateOwned::Unknown(_) => Err("it is of a later version".to_owned()),
    }
}

/// The parts of the arrows of `moment` and the value beside each.
pub(crate) fn drawn(built: &Built, moment: &Moment, inks: Inks) -> (Vec<Part>, Vec<Mark>) {
    let (mut parts, mut marks) = (Vec::new(), Vec::new());
    for ArrowAtOwned { shows, state, .. } in moment.arrows() {
        let ArrowStateOwned::Held { from, to, taken, .. } = state else {
            continue;
        };
        let Ok(text) = state_text(state) else { continue };
        let (line, ink) = (Line::between(*from, *to), inks.ink(*shows));
        let drawn = if is_torque(*shows) {
            built.guides.turned(&line, ink)
        } else {
            built.guides.arrow(&line, ink)
        };
        let is_old = words::stale(taken.age).is_some();
        parts.extend(drawn.parts.into_iter().map(|part| if is_old { part.see_through(OLD) } else { part }));
        let text = if drawn.is_cut { format!("{text}, drawn shorter") } else { text };
        marks.push(Mark::point(drawn.label, text).color(ink));
    }
    (parts, marks)
}

/// The largest of 1, 2 and 5 of a power of ten that is drawn at most `room` metres long where one is `one`, and its length.
fn round_one(one: PoseLength, room: f32) -> Option<(f64, f64)> {
    let most = f64::from(room) / one.get();
    if !most.is_finite() || most <= 0.0 {
        return None;
    }
    let power = 10_f64.powf(most.log10().floor());
    // a hair of room for a number that is a round one but for its last digit
    let round = [5.0, 2.0, 1.0].into_iter().map(|step| step * power).find(|round| *round <= most * 1.000_001)?;
    Some((round, round * one.get()))
}

/// How long one round number is drawn: "5 N is 50 mm long".
fn scale_text(shows: ArrowShows, scale: ArrowScale, room: f32) -> Option<String> {
    let is_torque = is_torque(shows);
    let (number, length) = round_one(if is_torque { scale.torque } else { scale.force }, room)?;
    let number = words::brief(number, unit_of(shows));
    let length = square(length as f32);
    Some(if is_torque {
        format!("torque: {number} has a radius of {length}")
    } else {
        format!("force: {number} is {length} long")
    })
}

/// How long the arrows are drawn, and which have no value.
pub(crate) fn legend(ui: &mut Ui, (set, built): (&PoseSetOwned, &Built), moment: Option<&Moment>) {
    if set.arrows.is_empty() {
        return;
    }
    let inks = Inks::of(&Tokens::of_ui(ui));
    ui.horizontal_wrapped(|ui| {
        for (shows, about) in [
            (ArrowShows::Force, "An arrow points where the force does. Its value stands at its tip."),
            (ArrowShows::Torque, "A turned arrow goes about the axis of its joint, the way the torque does."),
        ] {
            let is_there = set.arrows.iter().any(|arrow| is_torque(arrow.shows) == is_torque(shows));
            let text = is_there.then(|| scale_text(shows, set.arrow_scale, built.guides.square)).flatten();
            if let Some(text) = text {
                let about = format!("{about} One too short to see is a dot with its value; an old one is see-through.");
                swatch(ui, (inks.ink(shows), &text), &about);
            }
        }
    });
    if let Some(text) = moment.and_then(missing) {
        let about = "Nobody knows these values at the playhead. That is not the same as 0, so nothing is drawn.";
        Tip::new("No arrow").text(about).show(ui.muted_label(&text));
    }
}

/// The arrows of `moment` without a value, each with the reason; `None` where all have one.
pub(crate) fn missing(moment: &Moment) -> Option<String> {
    let missing = moment.arrows().iter().filter_map(|arrow| {
        let why = state_text(&arrow.state).err()?;
        Some(format!("{} ({why})", name_of(&arrow.place, arrow.shows)))
    });
    let missing: Vec<String> = missing.collect();
    (!missing.is_empty()).then(|| format!("No arrow: {}", missing.join(", ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_legend_tells_the_length_of_a_round_number() {
        let scale = |force| ArrowScale {
            force: PoseLength::bounded(force),
            torque: PoseLength::bounded(0.05),
        };
        let text = |shows, scale, room| scale_text(shows, scale, room).expect("a scale above 0");
        assert_eq!(text(ArrowShows::Force, scale(0.01), 0.1), "force: 10 N is 100 mm long");
        assert_eq!(text(ArrowShows::Force, scale(0.003), 0.1), "force: 20 N is 60 mm long");
        assert_eq!(text(ArrowShows::Force, scale(10.0), 0.5), "force: 0.05 N is 500 mm long");
        assert_eq!(text(ArrowShows::Torque, scale(0.01), 0.5), "torque: 10 Nm has a radius of 500 mm");
    }
}
