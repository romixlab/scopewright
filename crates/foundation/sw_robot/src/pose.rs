//! The place of every part, from the values of the joints.

use crate::place::{Place, Position, Turn};
use crate::tree::{Follow, Joint, JointIndex, JointValue, Kind, PartIndex, Robot, at};
use crate::units::radians;
use std::fmt;

/// Where a robot's parts are at one moment, and how its joints stand.
#[derive(Debug, Clone, PartialEq)]
pub struct Pose {
    parts: Vec<Placed>,
    joints: Vec<JointState>,
}

/// The place of a part, seen from the root of the robot.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Placed {
    /// Every joint between it and the root has a value.
    Known(Place),
    /// A joint on the way has no value, so nobody knows where the part is.
    Unknown {
        /// The first such joint from the root.
        joint: JointIndex,
        /// Where the part would be if each such joint stood as the file draws it. It is no measurement: a picture that
        /// uses it must show so.
        drawn: Place,
    },
}

/// How a joint stands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum JointState {
    /// It never moves.
    Fixed,
    /// It has a value, within its limits where it has some.
    Within(JointValue),
    /// It has a value outside its limits. The parts are placed by it as it is.
    Beyond {
        /// The value.
        value: JointValue,
        /// How far it is outside: below 0 under the least, above 0 over the most.
        by: JointValue,
    },
    /// It has no value, or follows a joint that has none.
    Missing,
    /// Its value is larger than any robot has: over 1e9, or infinite.
    Absurd,
}

/// Why values do not fit a robot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueError {
    /// The robot has no such joint.
    NoJoint(JointIndex),
    /// The joint does not move, or has values of another kind.
    WrongKind(JointIndex),
}

impl fmt::Display for ValueError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoJoint(joint) => write!(f, "the robot has no joint {}", joint.get()),
            Self::WrongKind(joint) => write!(f, "the joint {} does not take such a value", joint.get()),
        }
    }
}

impl std::error::Error for ValueError {}

impl Pose {
    /// The places of the parts, in the order of [`Robot::parts`].
    pub fn parts(&self) -> &[Placed] {
        &self.parts
    }

    /// How the joints stand, in the order of [`Robot::joints`].
    pub fn joints(&self) -> &[JointState] {
        &self.joints
    }

    /// The place of one part.
    pub fn part(&self, part: PartIndex) -> Option<Placed> {
        self.parts.get(at(part)).copied()
    }

    /// How one joint stands.
    pub fn joint(&self, joint: JointIndex) -> Option<JointState> {
        self.joints.get(at(joint)).copied()
    }
}

impl JointState {
    /// The value, within its limits or not; `None` where there is none.
    pub const fn value(self) -> Option<JointValue> {
        match self {
            Self::Within(value) | Self::Beyond { value, .. } => Some(value),
            Self::Fixed | Self::Missing | Self::Absurd => None,
        }
    }
}

impl Placed {
    /// Where it is or would be drawn.
    const fn place(self) -> Place {
        match self {
            Self::Known(place) | Self::Unknown { drawn: place, .. } => place,
        }
    }

    /// The place `next` in the frame of this one, no better known than this one.
    fn then(self, next: Place) -> Self {
        match self {
            Self::Known(place) => Self::Known(place.then(next)),
            Self::Unknown { joint, drawn } => Self::Unknown { joint, drawn: drawn.then(next) },
        }
    }
}

impl Robot {
    /// Where every part is with these values. The root is at the origin.
    ///
    /// A joint that moves and is not in `values` is [`JointState::Missing`], and what hangs on it is
    /// [`Placed::Unknown`]. A joint that follows another needs no value; given one, it keeps that, since it was
    /// measured. The last of two values for one joint counts.
    ///
    /// # Errors
    ///
    /// A joint that is not there, or a value of another kind than the joint has. A value that is absurdly large is no
    /// error: the pose says so for that joint, and the other joints are placed.
    pub fn pose(&self, values: &[(JointIndex, JointValue)]) -> Result<Pose, ValueError> {
        let mut given = vec![None; self.joints.len()];
        for (index, value) in values {
            let joint = self.joints.get(at(*index)).ok_or(ValueError::NoJoint(*index))?;
            if !joint.kind.takes(*value) {
                return Err(ValueError::WrongKind(*index));
            }
            if let Some(given) = given.get_mut(at(*index)) {
                *given = Some(*value);
            }
        }
        let joints: Vec<_> = self.joints.iter().zip(&given).map(|(joint, own)| joint.state(*own, &given)).collect();
        let mut parts = vec![Placed::Known(Place::default()); self.parts.len()];
        for index in &self.order {
            let (Some(joint), Some(state)) = (self.joints.get(at(*index)), joints.get(at(*index))) else {
                continue;
            };
            let Some(parent) = parts.get(at(joint.parent)).copied() else {
                continue;
            };
            let place = joint.placed(*index, *state, parent);
            if let Some(part) = parts.get_mut(at(joint.child)) {
                *part = place;
            }
        }
        Ok(Pose { parts, joints })
    }
}

impl Joint {
    /// How it stands with its own value `own`, or by its leader's among all that are `given`.
    fn state(&self, own: Option<JointValue>, given: &[Option<JointValue>]) -> JointState {
        if !self.kind.moves() {
            return JointState::Fixed;
        }
        let led = |follow: Follow| Some(follow.value(given.get(at(follow.leader)).copied().flatten()?));
        let Some(value) = own.or_else(|| self.follows.and_then(led)) else {
            return JointState::Missing;
        };
        if !value.is_sane() {
            return JointState::Absurd;
        }
        match self.kind.outside(value) {
            Some(by) => JointState::Beyond { value, by },
            None => JointState::Within(value),
        }
    }

    /// The place of the child, on a parent at `parent`.
    fn placed(&self, index: JointIndex, state: JointState, parent: Placed) -> Placed {
        let value = state.value().or(self.rest).or_else(|| self.kind.zero());
        let moved = value.map_or_else(Place::default, |value| self.moved(value));
        let place = self.origin.then(moved);
        match (parent, state) {
            (Placed::Known(_), JointState::Missing | JointState::Absurd) => {
                Placed::Unknown { joint: index, drawn: parent.place().then(place) }
            }
            _ => parent.then(place),
        }
    }

    /// How the child has moved in the frame of the joint.
    fn moved(&self, value: JointValue) -> Place {
        let zero = self.rest.and_then(JointValue::number).unwrap_or_default();
        let from_rest = value.number().unwrap_or_default() - zero;
        match (self.kind, value) {
            (Kind::Turning { axis, .. } | Kind::Continuous { axis, .. }, _) => self.about_anchor(Turn::about(axis, radians(from_rest))),
            (Kind::Sliding { axis, .. }, _) => Place { at: axis.step(from_rest), turn: Turn::NONE },
            (Kind::Ball { .. }, JointValue::Turn(turn)) => self.about_anchor(turn),
            (Kind::Free, JointValue::Place(place)) => place,
            _ => Place::default(),
        }
    }

    /// Turned about the anchor, which stays where it is.
    fn about_anchor(&self, turn: Turn) -> Place {
        let [x, y, z] = self.anchor.numbers();
        let back = Place { at: Position::of([-x, -y, -z]), turn: Turn::NONE };
        Place { at: self.anchor, turn }.then(back)
    }
}

impl Follow {
    /// The value of the follower where the leader has `leader`.
    fn value(self, leader: JointValue) -> JointValue {
        let moved = leader.number().unwrap_or_default() * self.factor;
        self.offset.with_number(moved + self.offset.number().unwrap_or_default())
    }
}

impl Kind {
    /// How far `value` is outside the limits; `None` where it is within.
    fn outside(self, value: JointValue) -> Option<JointValue> {
        let number = value.number();
        let beyond = |from: f64, to: f64| {
            let number = number?;
            let by = if number < from { number - from } else { number - to };
            (number < from || number > to).then(|| value.with_number(by))
        };
        match (self, value) {
            (Self::Turning { range, .. }, _) => beyond(range.from.get(), range.to.get()),
            (Self::Sliding { range: Some(range), .. }, _) => beyond(range.from.get(), range.to.get()),
            (Self::Ball { most: Some(most) }, JointValue::Turn(turn)) => {
                let over = (turn.angle() - most).get();
                (over > 0.0).then(|| JointValue::Angle(radians(over)))
            }
            _ => None,
        }
    }
}
