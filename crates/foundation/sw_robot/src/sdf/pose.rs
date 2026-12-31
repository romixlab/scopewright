//! The element `<pose>`: a place, and the frame it is seen from.

use crate::error::{RobotError, Why};
use crate::place::{Place, Position, Turn};
use crate::units::radians;
use crate::xml::{El, numbers_of};

/// A place as a file says it.
pub(super) struct Said<'a> {
    pub(super) place: Place,
    /// The frame it is seen from; `None` where the file does not name one.
    pub(super) seen_from: Option<&'a str>,
}

/// An attribute; `None` where it is not there or empty, which is the same in SDF.
pub(super) fn filled<'a>(element: El<'a>, name: &str) -> Option<&'a str> {
    element.attribute(name).map(str::trim).filter(|value| !value.is_empty())
}

/// Whether the text says yes; `what` is what it stands for.
pub(super) fn is_yes(element: El<'_>, what: &'static str, text: &str) -> Result<bool, RobotError> {
    match text {
        "true" | "1" => Ok(true),
        "false" | "0" => Ok(false),
        _ => Err(element.bad(what, text)),
    }
}

/// The `<pose>` in the element: none is right there and not turned.
pub(super) fn read(element: El<'_>) -> Result<Said<'_>, RobotError> {
    let Some(pose) = element.child("pose") else {
        return Ok(Said { place: Place::default(), seen_from: None });
    };
    // SDF 1.5 and 1.6 have the attribute, and never said what it does
    if let Some(frame) = filled(pose, "frame") {
        let what = format!("the frame {:?} of a pose", crate::file_path::told(frame));
        return Err(pose.refuse(Why::Needs { what }));
    }
    Ok(Said { place: place(pose)?, seen_from: filled(pose, "relative_to") })
}

fn place(pose: El<'_>) -> Result<Place, RobotError> {
    let text = pose.text()?;
    if text.is_empty() {
        return Ok(Place::default());
    }
    let is_degrees = is_yes(pose, "degrees", filled(pose, "degrees").unwrap_or("false"))?;
    let place = match filled(pose, "rotation_format") {
        None | Some("euler_rpy") => numbers_of(text).map(|numbers| by_angles(numbers, is_degrees)),
        Some("quat_xyzw") => numbers_of(text).and_then(by_quaternion),
        Some(other) => return Err(pose.bad("rotation_format", other)),
    };
    place.ok_or_else(|| pose.bad("pose", text))
}

fn by_angles([x, y, z, roll, pitch, yaw]: [f64; 6], is_degrees: bool) -> Place {
    let angles = [roll, pitch, yaw].map(|angle| radians(if is_degrees { angle.to_radians() } else { angle }));
    Place { at: Position::of([x, y, z]), turn: Turn::roll_pitch_yaw(angles) }
}

/// The file has w last.
fn by_quaternion([x, y, z, qx, qy, qz, qw]: [f64; 7]) -> Option<Place> {
    Some(Place {
        at: Position::of([x, y, z]),
        turn: Turn::from_wxyz([qw, qx, qy, qz])?,
    })
}
