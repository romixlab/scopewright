//! The pose at a time: each bound joint holds its own last sample at or before it.
//!
//! The numbers of all joints are read in one go. A joint without one says why, and is never taken for one at 0.

use crate::convention::{numbers_of, turned};
use crate::units::{Sort, amount, meant, other_dimension};
use crate::{Answer, arrows, colours, short, unfit};
use sw_api_types::{RunId, SessionSpan, SessionTime, SourceRefOwned};
use sw_poses_api::{
    ArrowAtOwned, BaseAt, BaseBindingOwned, ColourAtOwned, JointAtOwned, JointBindingOwned, JointStateAt, JointValue, NoValue,
    NumberPickOwned, PartAtOwned, PoseErrorOwned, PoseMomentOwned, PoseSetOwned, PoseUnit, Quaternion, Sense, Taken, TurnNumbersOwned,
    TurnOrder,
};
use sw_robot::{JointIndex, JointState, Kind, Metres, PartIndex, Place, Placed, Pose, Position, Radians, Robot, Turn};
use sw_track_reads::{HeldNumber, HeldNumbers, NoNumbers, NumberPick, NumbersAt, NumbersWanted, Reply, TrackHost, numbers_at, numbers_in};
use ww_api::prelude::MaxLen;
use ww_si::{Count, Index};

/// How a robot stands at a time, as its tracks say.
#[derive(Debug, Clone, PartialEq)]
pub struct Moment {
    at: SessionTime,
    /// The bound joints in the order of the set, each with its value or why it has none.
    joints: Vec<(String, JointStateAt)>,
    base: Option<BaseAt>,
    /// How the base is turned; `None` where it is not bound or has no value.
    turn: Option<Turn>,
    /// Where the parts are.
    pose: Pose,
    unbound: u16,
    arrows: Vec<ArrowAtOwned>,
    colours: Vec<ColourAtOwned>,
}

/// Reads how the joints `set` binds stand `at` a time, where the parts of `robot` are, and its arrows and colours. The tracks of
/// the joints are read in one go, and those of the arrows and colours in another; it may wait for the disk, so a window calls it
/// off its thread.
///
/// # Errors
///
/// When the project does not read. A track that does not read says so for its joint.
pub fn moment_at(session: &impl TrackHost, (set, robot): (&PoseSetOwned, &Robot), at: SessionTime) -> Reply<Moment> {
    let said = numbers_at(session, at, &all_wanted(set))?;
    let mut moment = moment_of((set, robot), at, &said);
    let shown: Vec<_> = arrows::wanted(set).chain(colours::wanted(set)).collect();
    if !shown.is_empty() {
        moment.show((set, robot), &numbers_at(session, at, &shown)?);
    }
    Ok(moment)
}

/// As [moment_at], read from the recording `run` alone, without arrows and colours.
///
/// # Errors
///
/// As [moment_at].
pub(crate) fn moment_in(session: &impl TrackHost, run: RunId, ((set, robot), at): ((&PoseSetOwned, &Robot), SessionTime)) -> Reply<Moment> {
    let said = numbers_in(session, run, (at, &all_wanted(set)))?;
    Ok(moment_of((set, robot), at, &said))
}

/// The numbers of the joints of `set`, then those of its base.
fn all_wanted(set: &PoseSetOwned) -> Vec<NumbersWanted> {
    set.joints.iter().map(wanted_of).chain(set.base.as_ref().map(base_wanted)).collect()
}

/// The moment the numbers `said` make: one for each joint of `set`, then that of its base.
fn moment_of((set, robot): (&PoseSetOwned, &Robot), at: SessionTime, said: &[NumbersAt]) -> Moment {
    let missing = NumbersAt::Missing(NoNumbers::NoTrack);
    let values: Vec<_> = (set.joints.iter().enumerate())
        .map(|(nth, binding)| value_of(robot, binding, said.get(nth).unwrap_or(&missing)))
        .collect();
    let given: Vec<_> = values
        .iter()
        .filter_map(|value| value.as_ref().ok())
        .map(|(index, value, _)| (*index, *value))
        .collect();
    // each value is of the kind of its joint, so that none is refused
    let pose = robot.pose(&given).expect("values that fit their joints");
    let joints = set.joints.iter().zip(values).map(|(binding, value)| {
        let state = match value {
            Ok((index, _, held)) => state_of(pose.joint(index), taken(held, at)),
            Err(why) => JointStateAt::NoValue { why },
        };
        (binding.joint.to_string(), state)
    });
    let joints = joints.collect();
    let based = set.base.as_ref().map(|base| turned_at(base, said.get(set.joints.len()).unwrap_or(&missing), at));
    let is_bound = |name: &Option<String>| set.joints.iter().any(|bound| Some(bound.joint.as_str()) == name.as_deref());
    let open = robot
        .joints()
        .iter()
        .filter(|joint| joint.kind.moves() && joint.follows.is_none() && !is_bound(&joint.name));
    Moment {
        at,
        joints,
        base: based.map(|based| based.map_or_else(|why| BaseAt::NoValue { why }, |(base, _)| base)),
        turn: based.and_then(Result::ok).map(|(_, turn)| turn),
        unbound: u16::try_from(open.count()).unwrap_or(u16::MAX),
        pose,
        arrows: Vec::new(),
        colours: Vec::new(),
    }
}

impl Moment {
    /// Takes in what `set` shows beside the pose, from the numbers `said`: those of the arrows, then those of the colours.
    pub(crate) fn show(&mut self, (set, robot): (&PoseSetOwned, &Robot), said: &[NumbersAt]) {
        let (of_arrows, of_colours) = said.split_at(arrows::wanted(set).count().min(said.len()));
        self.arrows = arrows::arrows_of((set, robot), self, of_arrows);
        self.colours = colours::colours_of((set, self.at), of_colours);
    }

    /// When it is.
    #[must_use]
    pub fn at(&self) -> SessionTime {
        self.at
    }

    /// The arrows, in the order of the set.
    #[must_use]
    pub fn arrows(&self) -> &[ArrowAtOwned] {
        &self.arrows
    }

    /// The parts one quantity colours, in the order of the set.
    #[must_use]
    pub fn colours(&self) -> &[ColourAtOwned] {
        &self.colours
    }

    /// Why nobody knows how the root part is turned, where it is bound.
    pub(crate) fn no_turn(&self) -> Option<NoValue> {
        match self.base {
            Some(BaseAt::NoValue { why }) => Some(why),
            _ => None,
        }
    }

    /// Where the parts are, seen from the root part, which is not turned.
    #[must_use]
    pub fn pose(&self) -> &Pose {
        &self.pose
    }

    /// How the root part is turned in a world with Z up; `None` where nothing says so.
    #[must_use]
    pub fn turn(&self) -> Option<Turn> {
        self.turn
    }

    /// The bound joints in the order of the set, each with its value or why it has none.
    #[must_use]
    pub fn joints(&self) -> &[(String, JointStateAt)] {
        &self.joints
    }

    /// The moment as the command API tells it.
    #[must_use]
    pub fn told(&self) -> PoseMomentOwned {
        let of_joints = self.joints.iter().filter_map(|(_, state)| match state {
            JointStateAt::Held { taken, .. } => Some(*taken),
            _ => None,
        });
        let of_base = match self.base {
            Some(BaseAt::Held { taken, .. }) => Some(taken),
            _ => None,
        };
        let taken: Vec<Taken> = of_joints.chain(of_base).collect();
        let joints = self.joints.iter().map(|(name, state)| JointAtOwned { joint: short(name), state: *state });
        PoseMomentOwned {
            at: self.at,
            joints: MaxLen::new(joints.collect()).expect("as many as the pose set has"),
            base: self.base,
            oldest: taken.iter().map(|taken| taken.age).max(),
            clock_error: taken.iter().filter_map(|taken| taken.clock_error).max(),
            unsure: Count::new(u16::try_from(taken.iter().filter(|taken| taken.clock_error.is_none()).count()).unwrap_or(u16::MAX)),
            unbound: Count::new(self.unbound),
        }
    }

    /// Where the part named `part` of `robot`, the robot of this moment, is.
    ///
    /// # Errors
    ///
    /// [PoseErrorOwned::NotInRobot] where it has no such part.
    pub fn part(&self, robot: &Robot, part: &str) -> Answer<PartAtOwned> {
        let index: PartIndex = robot.part(part).ok_or(PoseErrorOwned::NotInRobot)?;
        if let Some(BaseAt::NoValue { why }) = self.base {
            return Ok(PartAtOwned::NoBase { why });
        }
        let place = match self.pose.part(index).ok_or(PoseErrorOwned::NotInRobot)? {
            Placed::Known(place) => place,
            Placed::Unknown { joint, .. } => {
                let joint = robot.joints().get(usize::from(joint.get())).and_then(|joint| joint.name.as_deref());
                return Ok(PartAtOwned::NoJoint { joint: short(joint.unwrap_or_default()) });
            }
        };
        let base = Place { at: Position::default(), turn: self.turn.unwrap_or(Turn::NONE) };
        let Place { at, turn } = base.then(place);
        Ok(PartAtOwned::Known { x: at.x, y: at.y, z: at.z, turn: quaternion(turn) })
    }
}

fn quaternion(turn: Turn) -> Quaternion {
    let [w, x, y, z] = turn.wxyz();
    Quaternion { w, x, y, z }
}

/// Which number of an item `pick` means; `None` for one of a later version.
pub(crate) fn pick_of(pick: &NumberPickOwned) -> Option<NumberPick> {
    match pick {
        NumberPickOwned::Field(name) => Some(NumberPick::Field(name.to_string())),
        NumberPickOwned::Channel(channel) => Some(NumberPick::Channel(*channel)),
        NumberPickOwned::Whole => Some(NumberPick::Whole),
        NumberPickOwned::Unknown(_) => None,
    }
}

fn wanted_of(binding: &JointBindingOwned) -> NumbersWanted {
    one_wanted(&binding.source, &binding.number)
}

/// The number `pick` of the track `source`.
pub(crate) fn one_wanted(source: &SourceRefOwned, pick: &NumberPickOwned) -> NumbersWanted {
    NumbersWanted {
        source: source.clone(),
        picks: pick_of(pick).into_iter().collect(),
    }
}

fn base_wanted(base: &BaseBindingOwned) -> NumbersWanted {
    let count = numbers_of(base.order).unwrap_or_default();
    let picks = match &base.numbers {
        TurnNumbersOwned::Fields(fields) => fields.iter().map(|field| NumberPick::Field(field.0.to_string())).collect(),
        TurnNumbersOwned::ChannelsFrom(first) => {
            (first.get()..).take(count).map(|channel| NumberPick::Channel(Index::new(channel))).collect()
        }
        TurnNumbersOwned::Unknown(_) => Vec::new(),
    };
    NumbersWanted { source: base.source.clone(), picks }
}

/// What a joint of this kind takes as its one number.
pub(crate) const fn sort_of(kind: Kind) -> Option<Sort> {
    match kind {
        Kind::Turning { .. } | Kind::Continuous { .. } => Some(Sort::Angle),
        Kind::Sliding { .. } => Some(Sort::Length),
        Kind::Fixed | Kind::Ball { .. } | Kind::Free => None,
    }
}

/// The joint a binding names, and what it takes.
fn joint_of(robot: &Robot, binding: &JointBindingOwned) -> Option<(JointIndex, Sort)> {
    let index = robot.joint(binding.joint.as_str())?;
    Some((index, sort_of(robot.joints().get(usize::from(index.get()))?.kind)?))
}

/// Refuses `binding` where `robot` has no such joint, or one that takes something else than its number: `told` is the unit the
/// track of that tells, empty where it tells none.
///
/// # Errors
///
/// [PoseErrorOwned::NotInRobot], [PoseErrorOwned::BadBinding].
pub(crate) fn check_fits(robot: &Robot, (binding, told): (&JointBindingOwned, &str)) -> Answer<()> {
    robot.joint(binding.joint.as_str()).ok_or(PoseErrorOwned::NotInRobot)?;
    let (_, sort) = joint_of(robot, binding).ok_or_else(|| unfit("no single number moves this joint"))?;
    let wants = match sort {
        Sort::Angle => "this joint turns: its number and its zero are angles",
        Sort::Length => "this joint slides: its number and its zero are lengths",
    };
    let is_other = |unit: PoseUnit| crate::units::sort_of(unit).is_some_and(|own| own != sort);
    if binding.unit.is_some_and(is_other) || amount(binding.zero, sort).is_err() {
        return Err(unfit(wants));
    }
    other_dimension(told, sort).map_or(Ok(()), |why| Err(unfit(&why)))
}

/// The one number a track says and all it says of it, or why it says none.
pub(crate) fn one_held(said: &NumbersAt) -> Result<(&HeldNumber, &HeldNumbers), NoValue> {
    let held = held(said)?;
    let number = held.numbers.first().and_then(Option::as_ref).ok_or(NoValue::NoNumber)?;
    Ok((number, held))
}

/// The numbers a track says, or why it says none.
fn held(said: &NumbersAt) -> Result<&HeldNumbers, NoValue> {
    match said {
        NumbersAt::Held(held) => Ok(held),
        NumbersAt::Missing(why) => Err(match why {
            NoNumbers::NoTrack => NoValue::NoTrack,
            NoNumbers::Unreadable => NoValue::Unreadable,
            NoNumbers::BeforeFirst => NoValue::BeforeFirst,
            NoNumbers::Ended => NoValue::Ended,
            NoNumbers::Gap => NoValue::Gap,
        }),
    }
}

/// The value of the joint `binding` names.
fn value_of<'s>(
    robot: &Robot,
    binding: &JointBindingOwned,
    said: &'s NumbersAt,
) -> Result<(JointIndex, sw_robot::JointValue, &'s HeldNumbers), NoValue> {
    let mover = Mover::of(robot, binding)?;
    let (number, held) = one_held(said)?;
    Ok((mover.index, mover.value(number.number, &number.unit)?, held))
}

/// How the numbers of a binding move its joint: `sign x number x unit / ratio + zero`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Mover<'b> {
    index: JointIndex,
    sort: Sort,
    binding: &'b JointBindingOwned,
}

impl<'b> Mover<'b> {
    /// That of `binding` for a joint of `robot`.
    ///
    /// # Errors
    ///
    /// [NoValue::NoJoint] for one the robot does not have, or that no single number moves.
    pub(crate) fn of(robot: &Robot, binding: &'b JointBindingOwned) -> Result<Self, NoValue> {
        let (index, sort) = joint_of(robot, binding).ok_or(NoValue::NoJoint)?;
        Ok(Self { index, sort, binding })
    }

    /// The value of the joint where its track says `number`, in the unit with the symbol `unit`.
    ///
    /// # Errors
    ///
    /// Why the number is no value of the joint.
    pub(crate) fn value(&self, number: f64, unit: &str) -> Result<sw_robot::JointValue, NoValue> {
        let Self { binding, sort, .. } = *self;
        let meant = meant(unit, binding.unit, binding.counts_per_turn)?;
        if meant.sort != sort {
            return Err(NoValue::WrongKind);
        }
        let value = sign_of(binding.sense)? * number * meant.one / binding.ratio + amount(binding.zero, sort)?;
        if !value.is_finite() {
            return Err(NoValue::Absurd);
        }
        Ok(match sort {
            Sort::Angle => sw_robot::JointValue::Angle(Radians::bounded(value)),
            Sort::Length => sw_robot::JointValue::Length(Metres::bounded(value)),
        })
    }
}

/// The sign of a joint that moves in this sense.
const fn sign_of(sense: Sense) -> Result<f64, NoValue> {
    match sense {
        Sense::With => Ok(1.0),
        Sense::Against => Ok(-1.0),
        Sense::Unknown(_) => Err(NoValue::NoNumber),
    }
}

/// How a joint with a value stands, as the robot judges it.
fn state_of(state: Option<JointState>, taken: Taken) -> JointStateAt {
    let told = |value| match value {
        sw_robot::JointValue::Angle(angle) => Some(JointValue::Angle(angle)),
        sw_robot::JointValue::Length(length) => Some(JointValue::Length(length)),
        sw_robot::JointValue::Turn(_) | sw_robot::JointValue::Place(_) => None,
    };
    let (value, beyond) = match state {
        Some(JointState::Within(value)) => (told(value), None),
        Some(JointState::Beyond { value, by }) => (told(value), told(by)),
        Some(JointState::Absurd) => return JointStateAt::NoValue { why: NoValue::Absurd },
        Some(JointState::Fixed | JointState::Missing) | None => (None, None),
    };
    value.map_or(JointStateAt::NoValue { why: NoValue::NoJoint }, |value| JointStateAt::Held { value, beyond, taken })
}

/// When `held` was taken, seen from `at`.
pub(crate) fn taken(held: &HeldNumbers, at: SessionTime) -> Taken {
    Taken {
        since: held.since,
        age: SessionSpan::new(at.raw().saturating_sub(held.since.raw())),
        clock_error: held.clock_error,
    }
}

/// How the base is turned by what its track says.
fn turned_at(base: &BaseBindingOwned, said: &NumbersAt, at: SessionTime) -> Result<(BaseAt, Turn), NoValue> {
    let held = held(said)?;
    let is_quaternion = matches!(base.order, TurnOrder::Wxyz | TurnOrder::Xyzw);
    let number = |number: &Option<HeldNumber>| {
        let number = number.as_ref().ok_or(NoValue::NoNumber)?;
        if is_quaternion {
            return Ok(number.number);
        }
        let meant = meant(&number.unit, base.unit, None)?;
        if meant.sort == Sort::Angle {
            Ok(number.number * meant.one)
        } else {
            Err(NoValue::WrongKind)
        }
    };
    let numbers = held.numbers.iter().map(number).collect::<Result<Vec<_>, _>>()?;
    let found = turned(base, &numbers)?;
    let told = BaseAt::Held {
        turn: quaternion(found.turn),
        odd_length: found.odd_length,
        taken: taken(held, at),
    };
    Ok((told, found.turn))
}

#[cfg(test)]
#[expect(clippy::indexing_slicing, reason = "tests index what they built; a wrong index is a failed test")]
mod tests {
    use super::*;
    use sw_robot::{FilePath, MemoryFolder};
    use ww_si::Nanos;

    const SECOND: i64 = 1_000_000_000;
    const ARM: &str = r#"<robot name="crane">
      <link name="foot"/><link name="upper"/><link name="hand"/>
      <joint name="shoulder" type="revolute"><parent link="foot"/><child link="upper"/><axis xyz="0 0 1"/>
        <limit lower="-1" upper="1" effort="1" velocity="1"/></joint>
      <joint name="lift" type="prismatic"><parent link="upper"/><child link="hand"/><origin xyz="1 0 0"/><axis xyz="0 0 1"/>
        <limit lower="0" upper="0.4" effort="1" velocity="1"/></joint>
    </robot>"#;
    const SET: &str = r#"pose-set model="files/arm.urdf" {
        base track="arm/imu" channel=0 order=wxyz direction=body-to-world world=z-up
        joint shoulder track="arm/m1" unit=rev ratio=10.0 sign=-1 zero=(deg)90
        joint lift track="arm/m2"
    }"#;

    fn robot() -> Robot {
        let mut folder = MemoryFolder::new(None);
        let file = FilePath::new("arm.urdf").unwrap();
        folder.put(file.clone(), ARM.as_bytes().to_vec());
        sw_robot::read(&folder, &file).unwrap().robot
    }

    fn said(numbers: &[f64], unit: &str, (since, error): (i64, Option<u64>)) -> NumbersAt {
        NumbersAt::Held(HeldNumbers {
            numbers: numbers.iter().map(|number| Some(HeldNumber { number: *number, unit: unit.to_owned() })).collect(),
            since: SessionTime::new(Nanos::new(since * SECOND)),
            clock_error: error.map(Nanos::new),
            due: None,
        })
    }

    fn moment(said: &[NumbersAt]) -> Moment {
        let set = crate::text::read(SET).expect("a pose set");
        moment_of((&set, &robot()), SessionTime::new(Nanos::new(10 * SECOND)), said)
    }

    fn angle(state: &JointStateAt) -> f64 {
        match state {
            JointStateAt::Held { value: JointValue::Angle(angle), .. } => angle.get(),
            other => panic!("no angle: {other:?}"),
        }
    }

    #[test]
    fn a_joint_is_worked_out_and_the_parts_follow() {
        let half = core::f64::consts::FRAC_1_SQRT_2;
        let moment = moment(&[
            said(&[2.0], "", (9, Some(5))),
            said(&[250.0], "mm", (7, Some(40))),
            said(&[half, 0.0, 0.0, half], "", (10, None)),
        ]);
        let told = moment.told();
        // 90 degrees less two turns of the motor over 10
        let wanted = core::f64::consts::FRAC_PI_2 - 0.4 * core::f64::consts::PI;
        assert!((angle(&told.joints[0].state) - wanted).abs() < 1e-12);
        assert_eq!(told.oldest, Some(SessionSpan::new(3 * SECOND)), "the lift is the oldest");
        assert_eq!(told.clock_error, Some(Nanos::new(40)), "the largest that is known");
        assert_eq!((told.unsure, told.unbound), (Count::new(1), Count::new(0)));
        let PartAtOwned::Known { x, y, z, .. } = moment.part(&robot(), "hand").unwrap() else {
            panic!("the hand has a place")
        };
        // a metre ahead of the shoulder, on a base that looks to the left
        let looks = wanted + core::f64::consts::FRAC_PI_2;
        let off = (x.get() - looks.cos()).abs() + (y.get() - looks.sin()).abs() + (z.get() - 0.25).abs();
        assert!(off < 1e-9, "the hand is at {x:?} {y:?} {z:?}");
        assert_eq!(moment.part(&robot(), "tail"), Err(PoseErrorOwned::NotInRobot));
    }

    #[test]
    fn a_value_beyond_a_limit_stays_and_is_marked() {
        let told = moment(&[said(&[-10.0], "", (9, None)), said(&[0.5], "m", (9, None))]).told();
        let JointStateAt::Held { value, beyond, .. } = told.joints[1].state else {
            panic!("the lift has a value")
        };
        assert_eq!(value, JointValue::Length(Metres::bounded(0.5)));
        let Some(JointValue::Length(beyond)) = beyond else {
            panic!("it is over its most")
        };
        assert!((beyond.get() - 0.1).abs() < 1e-12);
    }

    #[test]
    fn a_joint_without_a_value_says_why_and_is_not_at_0() {
        let moment = moment(&[
            NumbersAt::Missing(NoNumbers::Gap),
            said(&[1.0], "V", (9, None)),
            said(&[0.0; 4], "", (9, None)),
        ]);
        let told = moment.told();
        assert_eq!(told.joints[0].state, JointStateAt::NoValue { why: NoValue::Gap });
        assert_eq!(told.joints[1].state, JointStateAt::NoValue { why: NoValue::WrongKind }, "volts move nothing");
        assert_eq!(told.base, Some(BaseAt::NoValue { why: NoValue::ZeroLength }));
        assert_eq!((told.oldest, told.clock_error), (None, None), "nothing is known");
        assert_eq!(moment.part(&robot(), "hand"), Ok(PartAtOwned::NoBase { why: NoValue::ZeroLength }));
    }

    #[test]
    fn a_part_behind_a_missing_joint_has_no_place() {
        let level = said(&[1.0, 0.0, 0.0, 0.0], "", (9, None));
        let moment = moment(&[NumbersAt::Missing(NoNumbers::BeforeFirst), said(&[0.0], "m", (9, None)), level]);
        let shoulder = PartAtOwned::NoJoint { joint: short("shoulder") };
        assert_eq!(moment.part(&robot(), "hand"), Ok(shoulder));
        assert!(matches!(moment.part(&robot(), "foot"), Ok(PartAtOwned::Known { .. })));
    }
}
