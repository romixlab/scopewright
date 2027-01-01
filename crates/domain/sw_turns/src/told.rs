//! An orientation as the commands take and tell it, and as a project keeps it.

use crate::NoConvention;
use eventfull_orientation::{
    About, AngleOrder, AngleUnit, Axis, AxisDirection, Direction, FormOwned, OrientationOwned, PartAtOwned, SourceOwned, Turn,
};
use sw_session_api as api;
use ww_api::prelude::MaxLen;
use ww_si::Index;

/// What is said of a part that a later version made.
const LATER: &str = "a part of it is from a later version";
/// How near to a right angle a pitch is taken for one: roll and yaw turn about one axis there.
const UPRIGHT: f64 = 1.0 - 1e-12;

const _: () = assert!(
    api::ORIENTATION_NAME_MAX == eventfull_orientation::NAME_BYTES_MAX,
    "a project keeps every name a command takes"
);
const _: () = assert!(
    api::ORIENTATION_FIELD_MAX == eventfull_orientation::FIELD_BYTES_MAX,
    "a project keeps every path a command takes"
);

fn later() -> NoConvention {
    NoConvention::Unusable(LATER.to_owned())
}

/// `text` as an answer holds it.
fn held<const MAX: usize>(text: &str) -> Result<MaxLen<String, MAX>, NoConvention> {
    MaxLen::new(text.to_owned()).map_err(|_long| NoConvention::Unusable(format!("a text of it is longer than {MAX} bytes")))
}

/// The orientation `of` as a command tells it.
///
/// # Errors
///
/// [NoConvention::Unusable] where a part of it is from a later version.
pub fn told(of: &OrientationOwned) -> Result<api::OrientationOwned, NoConvention> {
    let name = |text: &str| if text.is_empty() { Ok(None) } else { held(text).map(Some) };
    Ok(api::OrientationOwned {
        form: form_told(&of.form)?,
        direction: match of.direction {
            Direction::BodyToWorld => api::OrientationDirection::BodyToWorld,
            Direction::WorldToBody => api::OrientationDirection::WorldToBody,
            Direction::Unknown(_) => return Err(later()),
        },
        up: match of.up {
            AxisDirection::PlusX => api::OrientationUp::PlusX,
            AxisDirection::MinusX => api::OrientationUp::MinusX,
            AxisDirection::PlusY => api::OrientationUp::PlusY,
            AxisDirection::MinusY => api::OrientationUp::MinusY,
            AxisDirection::PlusZ => api::OrientationUp::PlusZ,
            AxisDirection::MinusZ => api::OrientationUp::MinusZ,
            AxisDirection::Unknown(_) => return Err(later()),
        },
        mounting: of.mounting.map(mounting_told),
        name: name(&of.name)?,
        frame: name(&of.frame)?,
    })
}

/// The orientation `of` of a command as a project keeps it.
///
/// # Errors
///
/// [NoConvention::Unusable] where a part of it is from a later version.
pub fn kept(of: &api::OrientationOwned) -> Result<OrientationOwned, NoConvention> {
    let name = |text: &Option<MaxLen<String, { api::ORIENTATION_NAME_MAX }>>| text.as_ref().map(|text| text.as_str().to_owned());
    Ok(OrientationOwned {
        name: name(&of.name).unwrap_or_default(),
        frame: name(&of.frame).unwrap_or_default(),
        form: form_kept(&of.form)?,
        direction: match of.direction {
            api::OrientationDirection::BodyToWorld => Direction::BodyToWorld,
            api::OrientationDirection::WorldToBody => Direction::WorldToBody,
            api::OrientationDirection::Unknown(_) => return Err(later()),
        },
        up: match of.up {
            api::OrientationUp::PlusX => AxisDirection::PlusX,
            api::OrientationUp::MinusX => AxisDirection::MinusX,
            api::OrientationUp::PlusY => AxisDirection::PlusY,
            api::OrientationUp::MinusY => AxisDirection::MinusY,
            api::OrientationUp::PlusZ => AxisDirection::PlusZ,
            api::OrientationUp::MinusZ => AxisDirection::MinusZ,
            api::OrientationUp::Unknown(_) => return Err(later()),
        },
        mounting: of.mounting.map(mounting_kept),
    })
}

fn form_told(form: &FormOwned) -> Result<api::OrientationFormOwned, NoConvention> {
    Ok(match form {
        FormOwned::Quaternion { w, x, y, z } => api::OrientationFormOwned::Quaternion {
            w: number_told(w)?,
            x: number_told(x)?,
            y: number_told(y)?,
            z: number_told(z)?,
        },
        FormOwned::Angles { first, second, third, about, unit, values } => api::OrientationFormOwned::Angles {
            first: axis_told(*first)?,
            second: axis_told(*second)?,
            third: axis_told(*third)?,
            about: match about {
                About::Fixed => api::OrientationAbout::Fixed,
                About::Turning => api::OrientationAbout::Turning,
                About::Unknown(_) => return Err(later()),
            },
            unit: match unit {
                None => None,
                Some(AngleUnit::Radians) => Some(api::OrientationUnit::Radians),
                Some(AngleUnit::Degrees) => Some(api::OrientationUnit::Degrees),
                Some(AngleUnit::Turns) => Some(api::OrientationUnit::Turns),
                Some(AngleUnit::Unknown(_)) => return Err(later()),
            },
            values: numbers_told(values)?,
        },
        FormOwned::Matrix { values } => api::OrientationFormOwned::Matrix { values: numbers_told(values)? },
        FormOwned::Unknown(_) => return Err(later()),
    })
}

fn form_kept(form: &api::OrientationFormOwned) -> Result<FormOwned, NoConvention> {
    Ok(match form {
        api::OrientationFormOwned::Quaternion { w, x, y, z } => FormOwned::Quaternion {
            w: number_kept(w)?,
            x: number_kept(x)?,
            y: number_kept(y)?,
            z: number_kept(z)?,
        },
        api::OrientationFormOwned::Angles { first, second, third, about, unit, values } => FormOwned::Angles {
            first: axis_kept(*first)?,
            second: axis_kept(*second)?,
            third: axis_kept(*third)?,
            about: match about {
                api::OrientationAbout::Fixed => About::Fixed,
                api::OrientationAbout::Turning => About::Turning,
                api::OrientationAbout::Unknown(_) => return Err(later()),
            },
            unit: match unit {
                None => None,
                Some(api::OrientationUnit::Radians) => Some(AngleUnit::Radians),
                Some(api::OrientationUnit::Degrees) => Some(AngleUnit::Degrees),
                Some(api::OrientationUnit::Turns) => Some(AngleUnit::Turns),
                Some(api::OrientationUnit::Unknown(_)) => return Err(later()),
            },
            values: values.iter().map(number_kept).collect::<Result<_, _>>()?,
        },
        api::OrientationFormOwned::Matrix { values } => FormOwned::Matrix {
            values: values.iter().map(number_kept).collect::<Result<_, _>>()?,
        },
        api::OrientationFormOwned::Unknown(_) => return Err(later()),
    })
}

fn axis_told(axis: Axis) -> Result<api::OrientationAxis, NoConvention> {
    Ok(match axis {
        Axis::X => api::OrientationAxis::X,
        Axis::Y => api::OrientationAxis::Y,
        Axis::Z => api::OrientationAxis::Z,
        Axis::Unknown(_) => return Err(later()),
    })
}

fn axis_kept(axis: api::OrientationAxis) -> Result<Axis, NoConvention> {
    Ok(match axis {
        api::OrientationAxis::X => Axis::X,
        api::OrientationAxis::Y => Axis::Y,
        api::OrientationAxis::Z => Axis::Z,
        api::OrientationAxis::Unknown(_) => return Err(later()),
    })
}

fn numbers_told<const MAX: usize>(values: &[SourceOwned]) -> Result<MaxLen<Vec<api::OrientationNumberOwned>, MAX>, NoConvention> {
    let values: Vec<_> = values.iter().map(number_told).collect::<Result<_, _>>()?;
    MaxLen::new(values).map_err(|_many| NoConvention::Unusable(format!("it has more than {MAX} numbers")))
}

fn number_told(number: &SourceOwned) -> Result<api::OrientationNumberOwned, NoConvention> {
    let at = match &number.at {
        PartAtOwned::Channel(channel) => api::OrientationPartOwned::Channel(Index::new(*channel)),
        PartAtOwned::Field(path) => api::OrientationPartOwned::Field(held(path)?),
        PartAtOwned::Unknown(_) => return Err(later()),
    };
    Ok(api::OrientationNumberOwned { track: number.track, at })
}

fn number_kept(number: &api::OrientationNumberOwned) -> Result<SourceOwned, NoConvention> {
    let at = match &number.at {
        api::OrientationPartOwned::Channel(channel) => PartAtOwned::Channel(channel.get()),
        api::OrientationPartOwned::Field(path) => PartAtOwned::Field(path.as_str().to_owned()),
        api::OrientationPartOwned::Unknown(_) => return Err(later()),
    };
    Ok(SourceOwned { track: number.track, at })
}

fn mounting_kept(mounting: api::OrientationMounting) -> Turn {
    let angles = [mounting.roll, mounting.pitch, mounting.yaw].map(|angle| angle.get().to_radians());
    Turn::of_angles(AngleOrder::ROLL_PITCH_YAW, angles)
}

/// The roll, the pitch and the yaw that make `turn`; the roll is 0 where the nose points straight up or down.
fn mounting_told(turn: Turn) -> api::OrientationMounting {
    let Turn { w, x, y, z } = turn;
    let sine = (2.0 * (w * y - z * x)).clamp(-1.0, 1.0);
    let (roll, yaw) = if sine.abs() >= UPRIGHT {
        (0.0, -2.0 * sine.signum() * x.atan2(w))
    } else {
        (
            (2.0 * (w * x + y * z)).atan2(1.0 - 2.0 * (x * x + y * y)),
            (2.0 * (w * z + x * y)).atan2(1.0 - 2.0 * (y * y + z * z)),
        )
    };
    let [roll, pitch, yaw] = [roll, sine.asin(), yaw].map(|angle| api::MountingAngle::bounded(angle.to_degrees()));
    api::OrientationMounting { roll, pitch, yaw }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api_types::TrackId;

    fn angle(degrees: f64) -> api::MountingAngle {
        api::MountingAngle::bounded(degrees)
    }

    #[test]
    fn what_a_command_sets_is_what_it_gets() {
        let field = |path: &str| SourceOwned::field(path);
        let forms = [
            FormOwned::Quaternion {
                w: SourceOwned::channel(3),
                x: SourceOwned::channel(0),
                y: SourceOwned::channel(1),
                z: SourceOwned::channel(2).of(TrackId(9)),
            },
            FormOwned::Angles {
                first: Axis::Z,
                second: Axis::Y,
                third: Axis::X,
                about: About::Turning,
                unit: Some(AngleUnit::Degrees),
                values: vec![field("yaw"), field("pitch"), field("roll")],
            },
            FormOwned::Matrix { values: (0..9).map(SourceOwned::channel).collect() },
        ];
        for form in forms {
            let of = OrientationOwned {
                name: "gripper".to_owned(),
                direction: Direction::WorldToBody,
                up: AxisDirection::MinusZ,
                ..OrientationOwned::of(form)
            };
            assert_eq!(kept(&told(&of).expect("told")).expect("kept"), of);
        }
    }

    #[test]
    fn a_mounting_is_the_same_turn_as_its_angles() {
        for (roll, pitch, yaw) in [
            (180.0, 0.0, 0.0),
            (10.0, -20.0, 30.0),
            (0.0, 90.0, 45.0),
            (30.0, 90.0, 0.0),
            (15.0, -90.0, 60.0),
        ] {
            let turn = mounting_kept(api::OrientationMounting { roll: angle(roll), pitch: angle(pitch), yaw: angle(yaw) });
            let again = mounting_kept(mounting_told(turn));
            assert!(turn.angle_to(again) < 1e-6, "{roll}, {pitch}, {yaw} came back as {again:?}, not {turn:?}");
        }
        let told = mounting_told(Turn::of_angles(AngleOrder::ROLL_PITCH_YAW, [0.1, 0.2, 0.3]));
        for (told, wanted) in [(told.roll, 0.1_f64), (told.pitch, 0.2), (told.yaw, 0.3)] {
            assert!((told.get() - wanted.to_degrees()).abs() < 1e-9, "{told:?}");
        }
    }
}
