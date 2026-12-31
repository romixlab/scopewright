//! The arrows of a robot at a time (FILE-37): a force from one to three lanes, a torque about the axis of its joint.

use crate::moment::{Moment, one_held, one_wanted, taken};
use crate::quantity::times;
use crate::short;
use crate::shown::{axis_of, unit_of};
use sw_poses_api::{
    ArrowAtOwned, ArrowBindingOwned, ArrowLaneOwned, ArrowPlaceOwned, ArrowScale, ArrowShows, ArrowStateOwned, ArrowValue, ArrowsAtOwned,
    NoValue, PoseForce, PoseLength, PosePoint, PoseSetOwned, PoseTorque, Sense, Taken, TurnAxis,
};
use sw_robot::{Axis, JointIndex, Metres, Place, Placed, Position, Robot, Turn};
use sw_track_reads::{NumbersAt, NumbersWanted};
use ww_api::prelude::MaxLen;

/// The numbers of the arrows of `set`: each lane of each.
pub(crate) fn wanted(set: &PoseSetOwned) -> impl Iterator<Item = NumbersWanted> + '_ {
    let lanes = set.arrows.iter().flat_map(|arrow| arrow.lanes.iter());
    lanes.map(|lane| one_wanted(&lane.source, &lane.number))
}

/// The arrows of `set` on `robot` as it stands at `moment`, from the numbers `said` of [wanted].
pub(crate) fn arrows_of((set, robot): (&PoseSetOwned, &Robot), moment: &Moment, said: &[NumbersAt]) -> Vec<ArrowAtOwned> {
    let mut rest = said;
    let arrows = set.arrows.iter().map(|arrow| {
        let (own, after) = rest.split_at(arrow.lanes.len().min(rest.len()));
        rest = after;
        let state = state_of((arrow, set.arrow_scale), (robot, moment), own).unwrap_or_else(|none| match none {
            Without::Value(why) => ArrowStateOwned::NoValue { why },
            Without::Place(joint) => ArrowStateOwned::NoPlace { joint: short(name_of(robot, joint)) },
        });
        ArrowAtOwned { place: arrow.place.clone(), shows: arrow.shows, state }
    });
    arrows.collect()
}

/// The arrows of `moment`, which are those of `set`, as the command API tells them.
#[must_use]
pub fn told(set: &PoseSetOwned, moment: &Moment) -> ArrowsAtOwned {
    ArrowsAtOwned {
        at: moment.at(),
        scale: set.arrow_scale,
        arrows: MaxLen::new(moment.arrows().to_vec()).expect("as many as the pose set has"),
    }
}

/// Why there is no arrow.
enum Without {
    /// A lane has no value.
    Value(NoValue),
    /// This joint has none, so nobody knows where the arrow is.
    Place(JointIndex),
}

impl From<NoValue> for Without {
    fn from(why: NoValue) -> Self {
        Self::Value(why)
    }
}

fn name_of(robot: &Robot, joint: JointIndex) -> &str {
    robot
        .joints()
        .get(usize::from(joint.get()))
        .and_then(|joint| joint.name.as_deref())
        .unwrap_or_default()
}

/// Where an arrow stands, in the world.
struct Stand {
    at: Position,
    turn: Turn,
    /// The axis of its joint, in the frame of its place.
    axis: Option<Axis>,
}

/// The place `place` of `robot` as it stands at `moment`.
fn stand(place: &ArrowPlaceOwned, (robot, moment): (&Robot, &Moment)) -> Result<Stand, Without> {
    let (part, anchor, axis) = match place {
        ArrowPlaceOwned::Joint(name) => {
            let index = robot.joint(name.as_str()).ok_or(NoValue::NoJoint)?;
            let joint = robot.joints().get(usize::from(index.get())).ok_or(NoValue::NoJoint)?;
            (joint.child, joint.anchor, axis_of(joint.kind))
        }
        ArrowPlaceOwned::Part(name) => (robot.part(name.as_str()).ok_or(NoValue::NoJoint)?, Position::default(), None),
        ArrowPlaceOwned::Unknown(_) => return Err(NoValue::NoJoint.into()),
    };
    match moment.pose().part(part).ok_or(NoValue::NoJoint)? {
        Placed::Known(place) => {
            let base = Place {
                at: Position::default(),
                turn: moment.turn().unwrap_or(Turn::NONE),
            };
            let place = base.then(place);
            Ok(Stand { at: place.point(anchor), turn: place.turn, axis })
        }
        Placed::Unknown { joint, .. } => Err(Without::Place(joint)),
    }
}

/// The arrow `arrow` drawn at this scale, from the numbers `said` of its lanes.
fn state_of(
    (arrow, scale): (&ArrowBindingOwned, ArrowScale),
    (robot, moment): (&Robot, &Moment),
    said: &[NumbersAt],
) -> Result<ArrowStateOwned, Without> {
    // each number first: a lane without one is told also where nobody knows the place
    let numbers = numbers_of(arrow, said)?;
    let taken = oldest(said, moment)?;
    let stand = stand(&arrow.place, (robot, moment))?;
    if arrow.shows == ArrowShows::ForceInWorld
        && let Some(why) = moment.no_turn()
    {
        return Err(why.into());
    }
    let sum = sum_of((arrow, &numbers), &stand)?;
    let (value, one) = value_of(arrow.shows, (&numbers, sum), scale)?;
    Ok(ArrowStateOwned::Held {
        value,
        from: point(stand.at),
        to: tip(stand.at, sum, one)?,
        taken,
    })
}

/// The `numbers` of the lanes of `arrow` put together, along the axes of the world.
fn sum_of((arrow, numbers): (&ArrowBindingOwned, &[f64]), stand: &Stand) -> Result<[f64; 3], NoValue> {
    let mut sum = [0.0_f64; 3];
    for (lane, number) in arrow.lanes.iter().zip(numbers) {
        let along = direction(lane, (stand, arrow.shows))?;
        for (sum, along) in sum.iter_mut().zip(along) {
            *sum += along * number;
        }
    }
    Ok(sum)
}

/// The value of an arrow with these `numbers`, whose `sum` is this, and how long one of it is drawn.
fn value_of(shows: ArrowShows, (numbers, sum): (&[f64], [f64; 3]), scale: ArrowScale) -> Result<(ArrowValue, PoseLength), NoValue> {
    if shows == ArrowShows::Torque {
        // it has one lane
        return Ok((ArrowValue::Torque(PoseTorque::bounded(numbers.iter().sum())), scale.torque));
    }
    let size = sum.iter().map(|along| along * along).sum::<f64>().sqrt();
    Ok((ArrowValue::Force(PoseForce::bounded(sane(size)?)), scale.force))
}

/// Where an arrow from `from` ends that shows `sum`, each one of it as long as `one`.
fn tip(from: Position, sum: [f64; 3], one: PoseLength) -> Result<PosePoint, NoValue> {
    let [x, y, z] = sum.map(|sum| sum * one.get());
    Ok(PosePoint { x: ahead(from.x, x)?, y: ahead(from.y, y)?, z: ahead(from.z, z)? })
}

/// `number`, refused where it is infinite or none.
fn sane(number: f64) -> Result<f64, NoValue> {
    number.is_finite().then_some(number).ok_or(NoValue::Absurd)
}

fn ahead(from: PoseLength, by: f64) -> Result<PoseLength, NoValue> {
    Ok(PoseLength::bounded(sane(from.get() + by)?))
}

/// The number of each lane of `arrow` in newtons or newton metres, along its axis. An arrow with one lane missing has no value.
fn numbers_of(arrow: &ArrowBindingOwned, said: &[NumbersAt]) -> Result<Vec<f64>, NoValue> {
    if said.len() != arrow.lanes.len() || said.is_empty() {
        return Err(NoValue::NoTrack);
    }
    let numbers = arrow.lanes.iter().zip(said).map(|(lane, said)| {
        let (number, _) = one_held(said)?;
        let times = times((&number.unit, arrow.unit.as_str()), unit_of(arrow.shows))?;
        let sign = match lane.sense {
            Sense::With => 1.0,
            Sense::Against => -1.0,
            Sense::Unknown(_) => return Err(NoValue::NoNumber),
        };
        sane(sign * number.number * times)
    });
    numbers.collect()
}

/// When the oldest of the numbers `said` was taken, and the largest error of their clocks: unknown where that of one is.
fn oldest(said: &[NumbersAt], moment: &Moment) -> Result<Taken, NoValue> {
    let mut oldest: Option<Taken> = None;
    for said in said {
        let (_, held) = one_held(said)?;
        let own = taken(held, moment.at());
        oldest = Some(oldest.map_or(own, |before| Taken {
            since: if own.age > before.age { own.since } else { before.since },
            age: own.age.max(before.age),
            clock_error: own.clock_error.zip(before.clock_error).map(|(own, before)| own.max(before)),
        }));
    }
    oldest.ok_or(NoValue::NoTrack)
}

/// Where the axis of `lane` points in the world, for an arrow at `stand`: one along the axes of the world stays where it is, and
/// the axis of a joint turns with the robot.
fn direction(lane: &ArrowLaneOwned, (stand, shows): (&Stand, ArrowShows)) -> Result<[f64; 3], NoValue> {
    let axis = match lane.axis {
        None => stand.axis.ok_or(NoValue::NoJoint)?,
        Some(TurnAxis::X) => Axis::X,
        Some(TurnAxis::Y) => Axis::Y,
        Some(TurnAxis::Z) => Axis::Z,
        Some(TurnAxis::Unknown(_)) => return Err(NoValue::NoNumber),
    };
    let along = axis.direction();
    if lane.axis.is_some() && shows == ArrowShows::ForceInWorld {
        return Ok(along);
    }
    let [x, y, z] = along.map(Metres::bounded);
    let Position { x, y, z } = stand.turn.apply(Position { x, y, z });
    Ok([x.get(), y.get(), z.get()])
}

fn point(Position { x, y, z }: Position) -> PosePoint {
    PosePoint { x, y, z }
}
