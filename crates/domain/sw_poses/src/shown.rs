//! What a pose set shows beside the pose: its arrows, its colours and its path, checked and changed (FILE-37).

use crate::bound::{LATER, check_number, check_source};
use crate::quantity::{NEWTON, NEWTON_METRE, factor};
use crate::{Answer, unfit};
use sw_poses_api::{
    ArrowBindingOwned, ArrowLaneOwned, ArrowPlaceOwned, ArrowScale, ArrowShows, ColourBindingOwned, POSE_ARROWS_MAX, PoseErrorOwned,
    PoseLength, PoseSetOwned, Sense, TRACE_SPAN_MAX, TraceBindingOwned, TurnAxis,
};
use sw_robot::{Axis, Kind, Robot};

/// How long arrows are drawn where nobody says: 10 mm for 1 N, and a radius of 50 mm for 1 N·m.
pub const ARROW_SCALE: ArrowScale = ArrowScale {
    force: PoseLength::bounded(0.01),
    torque: PoseLength::bounded(0.05),
};
/// The longest arrow of 1 N, the farthest a traced point is from the origin of its part, in metres.
const FAR_MAX: f64 = 1e6;

/// What an arrow that shows `shows` counts in.
#[must_use]
pub fn unit_of(shows: ArrowShows) -> &'static str {
    if is_torque(shows) { NEWTON_METRE } else { NEWTON }
}

/// Whether the numbers of a track that tells the unit `told` are what `shows` shows.
#[must_use]
pub fn is_unit_of(told: &str, shows: ArrowShows) -> bool {
    factor(told, unit_of(shows)).is_some()
}

/// Whether it is a torque, and not a force.
#[must_use]
pub fn is_torque(shows: ArrowShows) -> bool {
    matches!(shows, ArrowShows::Torque)
}

/// The place of the arrow of `set` at `place` that shows what `shows` does; a force is one whatever its axes are.
#[must_use]
pub fn arrow_at(set: &PoseSetOwned, (place, shows): (&ArrowPlaceOwned, ArrowShows)) -> Option<usize> {
    let is_it = |arrow: &ArrowBindingOwned| arrow.place == *place && is_torque(arrow.shows) == is_torque(shows);
    set.arrows.iter().position(is_it)
}

/// Binds an arrow in `set`, in place of the one of its kind at its place.
///
/// # Errors
///
/// [PoseErrorOwned::BadBinding] for one that means nothing, or for more arrows than a set has.
pub fn bind_arrow(set: &mut PoseSetOwned, arrow: ArrowBindingOwned) -> Answer<()> {
    check_arrow(&arrow).map_err(unfit)?;
    let there = arrow_at(set, (&arrow.place, arrow.shows));
    if let Some(bound) = there.and_then(|there| set.arrows.get_mut(there)) {
        *bound = arrow;
        return Ok(());
    }
    if set.arrows.len() >= POSE_ARROWS_MAX {
        return Err(unfit("a pose set binds at most 16 arrows"));
    }
    set.arrows.push(arrow);
    Ok(())
}

/// Takes the arrow at `place` away from `set` that shows what `shows` does.
///
/// # Errors
///
/// [PoseErrorOwned::NotBound] where there is none.
pub fn unbind_arrow(set: &mut PoseSetOwned, (place, shows): (&ArrowPlaceOwned, ArrowShows)) -> Answer<()> {
    let at = arrow_at(set, (place, shows)).ok_or(PoseErrorOwned::NotBound)?;
    set.arrows.remove(at);
    Ok(())
}

/// Sets how long the arrows of `set` are drawn.
///
/// # Errors
///
/// [PoseErrorOwned::BadBinding] for a length that is not above 0.
pub fn scale_arrows(set: &mut PoseSetOwned, scale: ArrowScale) -> Answer<()> {
    check_scale(scale).map_err(unfit)?;
    set.arrow_scale = scale;
    Ok(())
}

/// Colours the parts of `set` by one quantity, or takes the colours away.
///
/// # Errors
///
/// [PoseErrorOwned::BadBinding] for a quantity that means nothing.
pub fn bind_colour(set: &mut PoseSetOwned, colour: Option<ColourBindingOwned>) -> Answer<()> {
    colour.as_ref().map_or(Ok(()), check_colour).map_err(unfit)?;
    set.colour = colour;
    Ok(())
}

/// Names the point of `set` whose path is drawn, or takes the path away.
///
/// # Errors
///
/// [PoseErrorOwned::BadBinding] for a point nowhere, or a time that is none.
pub fn bind_trace(set: &mut PoseSetOwned, trace: Option<TraceBindingOwned>) -> Answer<()> {
    trace.as_ref().map_or(Ok(()), check_trace).map_err(unfit)?;
    set.trace = trace;
    Ok(())
}

/// Refuses an arrow that means nothing, whatever its robot is.
pub(crate) fn check_arrow(arrow: &ArrowBindingOwned) -> Result<(), &'static str> {
    let (ArrowPlaceOwned::Joint(name) | ArrowPlaceOwned::Part(name)) = &arrow.place else {
        return Err(LATER);
    };
    if name.is_empty() {
        return Err("the arrow has no joint and no part");
    }
    match arrow.shows {
        ArrowShows::Torque => check_torque(arrow)?,
        ArrowShows::Force | ArrowShows::ForceInWorld => check_force(arrow)?,
        ArrowShows::Unknown(_) => return Err(LATER),
    }
    if !arrow.unit.is_empty() && !is_unit_of(arrow.unit.as_str(), arrow.shows) {
        return Err("a force counts in N, a torque in Nm, each with a prefix or without");
    }
    arrow.lanes.iter().try_for_each(check_lane)
}

fn check_torque(arrow: &ArrowBindingOwned) -> Result<(), &'static str> {
    if !matches!(arrow.place, ArrowPlaceOwned::Joint(_)) {
        return Err("a torque turns about the axis of a joint, not about a part");
    }
    match &arrow.lanes[..] {
        [lane] if lane.axis.is_none() => Ok(()),
        _ => Err("a torque has one lane, about the axis of its joint"),
    }
}

fn check_force(arrow: &ArrowBindingOwned) -> Result<(), &'static str> {
    if arrow.lanes.is_empty() {
        return Err("a force has a lane for one axis at least");
    }
    let is_twice = |(nth, lane): (usize, &ArrowLaneOwned)| arrow.lanes.iter().take(nth).any(|before| before.axis == lane.axis);
    if arrow.lanes.iter().enumerate().any(is_twice) {
        return Err("two lanes of the arrow are along the same axis");
    }
    Ok(())
}

fn check_lane(lane: &ArrowLaneOwned) -> Result<(), &'static str> {
    if matches!(lane.axis, Some(TurnAxis::Unknown(_))) || matches!(lane.sense, Sense::Unknown(_)) {
        return Err(LATER);
    }
    check_source(&lane.source)?;
    check_number(&lane.number)
}

/// Refuses a scale that draws nothing.
pub(crate) fn check_scale(scale: ArrowScale) -> Result<(), &'static str> {
    let is_long = |length: PoseLength| length.get() > 0.0 && length.get() <= FAR_MAX;
    if is_long(scale.force) && is_long(scale.torque) {
        Ok(())
    } else {
        Err("the length of an arrow is above 0")
    }
}

/// Refuses colours that mean nothing.
pub(crate) fn check_colour(colour: &ColourBindingOwned) -> Result<(), &'static str> {
    if colour.name.is_empty() {
        return Err("the quantity has no name");
    }
    if !(colour.low < colour.high && (colour.high - colour.low).is_finite()) {
        return Err("the high end of the colours is a number above the low end");
    }
    for (nth, lane) in colour.parts.iter().enumerate() {
        if lane.part.is_empty() {
            return Err("the part has no name");
        }
        if colour.parts.iter().take(nth).any(|before| before.part == lane.part) {
            return Err("the part is coloured twice");
        }
        check_source(&lane.source)?;
        check_number(&lane.number)?;
    }
    Ok(())
}

/// Refuses a path of no point or no time.
pub(crate) fn check_trace(trace: &TraceBindingOwned) -> Result<(), &'static str> {
    if trace.part.is_empty() {
        return Err("the part has no name");
    }
    let is_near = |length: PoseLength| length.get().abs() <= FAR_MAX;
    if ![trace.point.x, trace.point.y, trace.point.z].into_iter().all(is_near) {
        return Err("the point is not on the robot");
    }
    if trace.span.get() <= 0 || trace.span > TRACE_SPAN_MAX {
        return Err("a path goes back for more than 0 s and at most an hour");
    }
    Ok(())
}

/// The axis a joint of this kind has.
pub(crate) const fn axis_of(kind: Kind) -> Option<Axis> {
    match kind {
        Kind::Turning { axis, .. } | Kind::Continuous { axis, .. } | Kind::Sliding { axis, .. } => Some(axis),
        Kind::Fixed | Kind::Ball { .. } | Kind::Free => None,
    }
}

/// Refuses an arrow at a joint or part `robot` does not have, and one along the axis of a joint without one.
///
/// # Errors
///
/// [PoseErrorOwned::NotInRobot], [PoseErrorOwned::BadBinding].
pub(crate) fn check_arrow_fits(robot: &Robot, arrow: &ArrowBindingOwned) -> Answer<()> {
    let has_axis = match &arrow.place {
        ArrowPlaceOwned::Joint(name) => {
            let index = robot.joint(name.as_str()).ok_or(PoseErrorOwned::NotInRobot)?;
            robot.joints().get(usize::from(index.get())).is_some_and(|joint| axis_of(joint.kind).is_some())
        }
        ArrowPlaceOwned::Part(name) => robot.part(name.as_str()).map(|_| false).ok_or(PoseErrorOwned::NotInRobot)?,
        ArrowPlaceOwned::Unknown(_) => return Err(unfit(LATER)),
    };
    if !has_axis && arrow.lanes.iter().any(|lane| lane.axis.is_none()) {
        return Err(unfit("there is no axis of a joint: name x, y or z"));
    }
    Ok(())
}

/// Refuses colours and a path of parts `robot` does not have.
///
/// # Errors
///
/// [PoseErrorOwned::NotInRobot].
pub(crate) fn check_parts<'p>(robot: &Robot, mut parts: impl Iterator<Item = &'p str>) -> Answer<()> {
    parts.all(|part| robot.part(part).is_some()).then_some(()).ok_or(PoseErrorOwned::NotInRobot)
}
