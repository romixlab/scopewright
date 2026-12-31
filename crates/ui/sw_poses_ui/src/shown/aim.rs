//! What a number does that is dropped on a part of the robot (FILE-37). Its unit says it: an angle or a length moves the joint, a
//! force or a torque is an arrow, any other quantity colours the part. A number without a unit asks the person.

use crate::binding::bound_to;
use crate::model::{Ask, Beside};
use crate::offers::Named;
use crate::rows::{Moves, Row};
use egui::Ui;
use sw_fields_ui::{DraggedField, FieldKind};
use sw_poses::bound::is_position;
use sw_poses::colours::takes;
use sw_poses::shown::{arrow_at, is_torque, is_unit_of, unit_of};
use sw_poses_api::{
    ARROW_LANES_MAX, ArrowBindingOwned, ArrowLaneOwned, ArrowPlaceOwned, ArrowShows, ColourBindingOwned, ColourLaneOwned, POSE_JOINTS_MAX,
    PoseSetOwned, Sense, TurnAxis,
};
use ve_theme::{ActionButton, UiExt as _};
use ww_api::prelude::MaxLen;

/// Why a name is refused.
const LONG: &str = "The name is longer than a binding holds.";
/// The three axes, in their order.
pub(crate) const AXES: [(TurnAxis, &str); 3] = [(TurnAxis::X, "x"), (TurnAxis::Y, "y"), (TurnAxis::Z, "z")];

/// A number and what the project tells of it.
#[derive(Debug, Clone)]
pub(crate) struct Taken {
    /// As it is shown.
    pub(crate) name: String,
    /// Its unit; empty where nobody says one.
    pub(crate) unit: String,
    pub(crate) of: Named,
}

impl Taken {
    pub(crate) fn of_field(field: &DraggedField, of: Named) -> Self {
        let unit = match &field.kind {
            FieldKind::Number(unit) => unit.clone(),
            FieldKind::Words | FieldKind::Samples | FieldKind::Column => String::new(),
        };
        Self { name: field.name.clone(), unit, of }
    }
}

/// A number over a part of the robot.
#[derive(Debug, Clone)]
pub(crate) struct Aim {
    pub(crate) part: String,
    pub(crate) number: Taken,
}

/// What it can do there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Way {
    Joint,
    Force,
    Torque,
    Colour,
}

impl Way {
    const ALL: [Self; 4] = [Self::Joint, Self::Force, Self::Torque, Self::Colour];

    const fn name(self) -> &'static str {
        match self {
            Self::Joint => "Moves its joint",
            Self::Force => "A force on it",
            Self::Torque => "A torque at its joint",
            Self::Colour => "Its colour",
        }
    }

    const fn about(self) -> &'static str {
        match self {
            Self::Joint => "Binds the joint that moves this part to the number",
            Self::Force => "Draws the number as an arrow at the part, along x, y or z of the part",
            Self::Torque => "Draws the number as a turned arrow about the axis of the joint",
            Self::Colour => "Colours the part by the number, on a scale with two ends",
        }
    }

    /// What a number with this unit does; `None` where the unit does not say.
    pub(crate) fn of_unit(unit: &str) -> Option<Self> {
        if unit.is_empty() {
            None
        } else if is_unit_of(unit, ArrowShows::Force) {
            Some(Self::Force)
        } else if is_unit_of(unit, ArrowShows::Torque) {
            Some(Self::Torque)
        } else if is_position(unit) {
            Some(Self::Joint)
        } else {
            Some(Self::Colour)
        }
    }

    /// The change that makes `aim` do this, in `set` with the joints `rows`; `row` is that of the part.
    ///
    /// # Errors
    ///
    /// Why it cannot.
    pub(crate) fn ask(self, aim: &Aim, set: &PoseSetOwned, row: Option<&Row>) -> Result<Ask, &'static str> {
        const NO_JOINT: &str = "No joint of the list moves this part by itself.";
        let row = row.ok_or(NO_JOINT);
        match self {
            Self::Joint => bound_to(row?, aim.number.of.clone()).map(Ask::Bind),
            Self::Force => {
                let part = MaxLen::new(aim.part.clone()).ok().ok_or(LONG)?;
                let place = ArrowPlaceOwned::Part(part);
                with_lane(set, (place, ArrowShows::Force), &aim.number).map(|arrow| Ask::Beside(Beside::Arrow(arrow)))
            }
            Self::Torque => {
                let row = row?;
                if let Moves::No(why) = row.moves {
                    return Err(why);
                }
                let joint = MaxLen::new(row.name.clone()).ok().ok_or(LONG)?;
                let place = ArrowPlaceOwned::Joint(joint);
                with_lane(set, (place, ArrowShows::Torque), &aim.number).map(|arrow| Ask::Beside(Beside::Arrow(arrow)))
            }
            Self::Colour => with_part(set.colour.as_ref(), &aim.part, &aim.number).map(|colour| Ask::Beside(Beside::Colour(Some(colour)))),
        }
    }
}

/// The axis the name of a number ends with: that of `fx`, `force.y` and `tool_Z`, none of `max`.
fn axis_in(name: &str) -> Option<TurnAxis> {
    let word = name.rsplit(|letter: char| !letter.is_alphanumeric()).next()?;
    if word.chars().count() > 2 {
        return None;
    }
    let last = word.chars().next_back()?.to_ascii_lowercase();
    AXES.into_iter().find(|(_, name)| name.starts_with(last)).map(|(axis, _)| axis)
}

/// The arrow of `set` at `place`, or a new one, with `number` as one of its lanes: along the axis its name says, else the first
/// free one. A torque has one lane alone.
///
/// # Errors
///
/// The arrow has a lane for each axis.
pub(crate) fn with_lane(
    set: &PoseSetOwned,
    (place, shows): (ArrowPlaceOwned, ArrowShows),
    number: &Taken,
) -> Result<ArrowBindingOwned, &'static str> {
    let bound = arrow_at(set, (&place, shows)).and_then(|nth| set.arrows.get(nth)).cloned();
    let mut arrow = bound.unwrap_or_else(|| ArrowBindingOwned { place, shows, lanes: MaxLen::default(), unit: MaxLen::default() });
    if arrow.unit.is_empty() && number.unit.is_empty() {
        // the name of the arrow says what it counts in where the track does not
        arrow.unit = MaxLen::new(unit_of(shows).to_owned()).ok().ok_or(LONG)?;
    }
    let (source, pick) = number.of.clone();
    let mut lane = ArrowLaneOwned { axis: None, source, number: pick, sense: Sense::With };
    if is_torque(shows) {
        arrow.lanes = MaxLen::default();
        arrow.lanes.push(lane);
        return Ok(arrow);
    }
    let is_free = |axis: &TurnAxis| arrow.lanes.iter().all(|lane| lane.axis != Some(*axis));
    let free = || AXES.into_iter().map(|(axis, _)| axis).find(|axis| is_free(axis));
    let axis = axis_in(&number.name).or_else(free).ok_or("The arrow has a lane along each axis already.")?;
    lane.axis = Some(axis);
    let there = arrow.lanes.iter().position(|lane| lane.axis == Some(axis));
    if let Some(own) = there.and_then(|there| arrow.lanes.get_mut(there)) {
        *own = lane;
    } else if arrow.lanes.len() < ARROW_LANES_MAX {
        arrow.lanes.push(lane);
    } else {
        return Err("The arrow has three lanes already.");
    }
    Ok(arrow)
}

/// The name and the two ends that a quantity of this unit starts with.
fn quantity_of(number: &Taken) -> (&str, f64, f64) {
    match number.unit.as_str() {
        "°C" | "degC" => ("temperature", 20.0, 80.0),
        "K" => ("temperature", 290.0, 350.0),
        "A" => ("current", 0.0, 10.0),
        "mA" => ("current", 0.0, 1_000.0),
        "V" => ("voltage", 0.0, 50.0),
        "W" => ("power", 0.0, 100.0),
        _ => ("quantity", 0.0, 100.0),
    }
}

/// `colour`, or a new quantity, with the part `part` coloured by `number`.
///
/// # Errors
///
/// The number counts in another unit than the scale, or every place is taken.
pub(crate) fn with_part(colour: Option<&ColourBindingOwned>, part: &str, number: &Taken) -> Result<ColourBindingOwned, &'static str> {
    let part = MaxLen::new(part.to_owned()).ok().ok_or(LONG)?;
    let (source, pick) = number.of.clone();
    let lane = ColourLaneOwned { part, source, number: pick };
    let mut colour = match colour {
        Some(colour) if takes(colour, &number.unit) => colour.clone(),
        Some(_) => return Err("The robot is coloured by a quantity of another unit. Take that away first."),
        None => {
            let (name, low, high) = quantity_of(number);
            ColourBindingOwned {
                name: MaxLen::new(name.to_owned()).ok().ok_or(LONG)?,
                low,
                high,
                unit: MaxLen::new(number.unit.clone())
                    .ok()
                    .ok_or("The unit of this number is longer than a binding holds.")?,
                parts: MaxLen::default(),
            }
        }
    };
    let there = colour.parts.iter().position(|own| own.part == lane.part);
    if let Some(own) = there.and_then(|there| colour.parts.get_mut(there)) {
        *own = lane;
    } else if colour.parts.len() < POSE_JOINTS_MAX {
        colour.parts.push(lane);
    } else {
        return Err("So many parts have a colour already that no more fit.");
    }
    Ok(colour)
}

impl Aim {
    /// Asks what the number does; the change, and whether the question is over.
    pub(crate) fn question(&self, ui: &mut Ui, set: &PoseSetOwned, row: Option<&Row>) -> (Option<Ask>, bool) {
        let mut answer = (None, false);
        ui.horizontal_wrapped(|ui| {
            ui.label(format!("{} tells no unit. What is it at {}?", self.number.name, sw_panels::shown(&self.part)));
            for way in Way::ALL {
                let ask = way.ask(self, set, row);
                let button = ActionButton::new(way.name(), way.about()).disabled_because(ask.as_ref().err().copied());
                if ui.add(button).clicked() {
                    answer = (ask.ok(), true);
                }
            }
            if ui.add(ActionButton::new("Nothing", "Drops the number: nothing changes")).clicked() {
                answer = (None, true);
            }
        });
        answer
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api_types::{DataPathOwned, RoleOwned, SourceRefOwned};
    use sw_poses::bound::empty;
    use sw_poses_api::NumberPickOwned;

    fn number(name: &str, unit: &str) -> Taken {
        let source = SourceRefOwned {
            role: RoleOwned(MaxLen::new("arm".to_owned()).expect("short")),
            path: MaxLen::new(name.to_owned()).expect("short"),
        };
        Taken {
            name: name.to_owned(),
            unit: unit.to_owned(),
            of: (source, NumberPickOwned::Whole),
        }
    }

    fn set() -> PoseSetOwned {
        empty(DataPathOwned(MaxLen::new("files/models/arm.urdf".to_owned()).expect("short")))
    }

    fn hand() -> ArrowPlaceOwned {
        ArrowPlaceOwned::Part(MaxLen::new("hand".to_owned()).expect("short"))
    }

    #[test]
    fn the_unit_says_what_a_number_does() {
        for (unit, way) in [
            ("N", Some(Way::Force)),
            ("mN", Some(Way::Force)),
            ("N·m", Some(Way::Torque)),
            ("deg", Some(Way::Joint)),
            ("mm", Some(Way::Joint)),
            ("°C", Some(Way::Colour)),
            ("A", Some(Way::Colour)),
            ("", None),
        ] {
            assert_eq!(Way::of_unit(unit), way, "{unit}");
        }
    }

    #[test]
    fn a_name_says_its_axis_by_its_last_letter_alone() {
        assert_eq!(axis_in("arm/fx"), Some(TurnAxis::X));
        assert_eq!(axis_in("tool: force.y"), Some(TurnAxis::Y));
        assert_eq!(axis_in("tool_Z"), Some(TurnAxis::Z));
        assert_eq!(axis_in("arm/max"), None);
        assert_eq!(axis_in(""), None);
    }

    #[test]
    fn numbers_dropped_one_after_the_other_make_one_arrow() {
        let mut set = set();
        for name in ["arm/fz", "arm/load", "arm/fz"] {
            let arrow = with_lane(&set, (hand(), ArrowShows::Force), &number(name, "N")).expect("there is room");
            set.arrows = MaxLen::new(vec![arrow]).expect("one");
        }
        let arrow = set.arrows.first().expect("one");
        let axes: Vec<_> = arrow.lanes.iter().map(|lane| lane.axis).collect();
        assert_eq!(
            axes,
            [Some(TurnAxis::Z), Some(TurnAxis::X)],
            "the same axis is taken anew, another goes to the first free one"
        );
        assert!(arrow.unit.is_empty(), "the track says it");
    }

    #[test]
    fn a_quantity_of_another_unit_does_not_join_the_colours() {
        let warm = with_part(None, "hand", &number("arm/warm", "°C")).expect("a new one");
        assert_eq!((warm.name.as_str(), warm.low, warm.high, warm.unit.as_str()), ("temperature", 20.0, 80.0, "°C"));
        assert!(with_part(Some(&warm), "upper", &number("arm/current", "A")).is_err());
        let more = with_part(Some(&warm), "upper", &number("arm/plain", "")).expect("it says no unit");
        assert_eq!(more.parts.len(), 2);
    }
}
