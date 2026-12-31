//! The tree of a robot: parts, the joints between them, and the shapes of a part.

use crate::file_path::FilePath;
use crate::place::{Axis, Place, Position, Turn};
use crate::units::{Metres, MetresPerSecond, NewtonMetres, Newtons, Radians, RadiansPerSecond, is_sane, metres, radians};
use exact_units::Index;

exact_units::unit! {
    /// The parts of a robot, counted.
    pub struct RobotPart = "part", base;
    /// The joints of a robot, counted.
    pub struct RobotJoint = "joint", base;
}

/// Which part of a robot, in the order of its file.
pub type PartIndex = Index<RobotPart, u16>;
/// Which joint of a robot, in the order of its file.
pub type JointIndex = Index<RobotJoint, u16>;

/// The place in a list that an index names.
pub(crate) fn at<Of>(index: Index<Of, u16>) -> usize {
    usize::from(index.get())
}

/// One stiff part of a robot.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Part {
    /// Its name; `None` where the file gives it none.
    pub name: Option<String>,
    /// What it looks like and what it touches with.
    pub shapes: Vec<Shape>,
}

/// A shape of a part.
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    /// Its place in the frame of the part.
    pub place: Place,
    /// The shape itself.
    pub form: Form,
    /// What it is for.
    pub role: Role,
}

/// What a shape is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// It shows the part.
    Seen,
    /// It stands for the part where things touch, usually coarser, and is not shown.
    Touched,
    /// Both.
    Both,
}

/// A shape about its own origin.
#[derive(Debug, Clone, PartialEq)]
pub enum Form {
    /// A box.
    Box {
        /// Its whole length along X, Y and Z.
        sides: [Metres; 3],
    },
    /// A ball.
    Sphere {
        /// Its radius.
        radius: Metres,
    },
    /// A cylinder along Z.
    Cylinder {
        /// Its radius.
        radius: Metres,
        /// Its whole length.
        length: Metres,
    },
    /// A cylinder along Z with half a ball at each end.
    Capsule {
        /// The radius of the cylinder and of the balls.
        radius: Metres,
        /// The length of the cylinder, without the balls.
        length: Metres,
    },
    /// A ball drawn out along X, Y and Z.
    Ellipsoid {
        /// Its three radii.
        radii: [Metres; 3],
    },
    /// The plane where Z is 0, seen from above.
    Plane {
        /// Its whole length along X and Y; `None` where it has no end.
        sides: [Option<Metres>; 2],
    },
    /// A mesh in a file of its own, which this crate does not open.
    Mesh {
        /// The file, inside the folder the robot was read from.
        path: FilePath,
        /// What each coordinate of the file is multiplied by along X, Y and Z, before the place. Below 0 it mirrors.
        scale: [f64; 3],
    },
}

/// A joint: how one part hangs on another and how it can move.
#[derive(Debug, Clone, PartialEq)]
pub struct Joint {
    /// Its name; `None` where the file gives it none.
    pub name: Option<String>,
    /// The part it hangs on.
    pub parent: PartIndex,
    /// The part that moves.
    pub child: PartIndex,
    /// The place of the joint in the frame of the parent.
    pub origin: Place,
    /// The point the axis goes through, in the frame of the joint.
    pub anchor: Position,
    /// How it moves.
    pub kind: Kind,
    /// The value it has where the file draws it; `None` is the value 0, or for a turn or a place none.
    pub rest: Option<JointValue>,
    /// The joint it follows, where it does not move by itself.
    pub follows: Option<Follow>,
}

impl Joint {
    /// A joint of this kind that puts `child` right onto `parent`.
    pub fn new(parent: PartIndex, child: PartIndex, kind: Kind) -> Self {
        Self {
            name: None,
            parent,
            child,
            origin: Place::default(),
            anchor: Position::default(),
            kind,
            rest: None,
            follows: None,
        }
    }
}

/// How a joint moves.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    /// Not at all.
    Fixed,
    /// About an axis, between two angles.
    Turning {
        /// The axis, in the frame of the joint.
        axis: Axis,
        /// The angles it can have.
        range: Span<Radians>,
        /// What else is at most.
        most: TurnMost,
    },
    /// About an axis, without an end.
    Continuous {
        /// The axis, in the frame of the joint.
        axis: Axis,
        /// What is at most.
        most: TurnMost,
    },
    /// Along an axis.
    Sliding {
        /// The axis, in the frame of the joint.
        axis: Axis,
        /// The lengths it can have; `None` where nothing ends it.
        range: Option<Span<Metres>>,
        /// What else is at most.
        most: SlideMost,
    },
    /// About any axis through its anchor.
    Ball {
        /// The farthest it turns from where it is not turned; `None` where nothing ends it.
        most: Option<Radians>,
    },
    /// In every way.
    Free,
}

/// From the least to the most value of a joint, both included. One of them is infinite where only the other is a limit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Span<T> {
    /// The least.
    pub from: T,
    /// The most.
    pub to: T,
}

/// What a joint that turns can do at most; `None` where the file does not say.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct TurnMost {
    /// Its speed.
    pub speed: Option<RadiansPerSecond>,
    /// Its torque.
    pub torque: Option<NewtonMetres>,
}

/// What a joint that slides can do at most; `None` where the file does not say.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SlideMost {
    /// Its speed.
    pub speed: Option<MetresPerSecond>,
    /// Its force.
    pub force: Option<Newtons>,
}

/// A joint moves with another: its value is that of the leader times `factor`, plus `offset`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Follow {
    /// The joint it follows.
    pub leader: JointIndex,
    /// How far it moves where the leader moves by 1. Both count in the unit of their own values.
    pub factor: f64,
    /// Its value where the leader has the value 0.
    pub offset: JointValue,
}

/// The value of a joint: what a sensor of it would measure.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum JointValue {
    /// Of a joint about an axis.
    Angle(Radians),
    /// Of a joint along an axis.
    Length(Metres),
    /// Of a ball joint.
    Turn(Turn),
    /// Of a free joint.
    Place(Place),
}

impl JointValue {
    /// The number of radians or metres; `None` where one number does not say it.
    pub(crate) const fn number(self) -> Option<f64> {
        match self {
            Self::Angle(angle) => Some(angle.get()),
            Self::Length(length) => Some(length.get()),
            Self::Turn(_) | Self::Place(_) => None,
        }
    }

    /// A value of the same sort with this number; one that has no single number stays as it is.
    pub(crate) fn with_number(self, number: f64) -> Self {
        match self {
            Self::Angle(_) => Self::Angle(radians(number)),
            Self::Length(_) => Self::Length(metres(number)),
            Self::Turn(_) | Self::Place(_) => self,
        }
    }

    /// Whether a robot can have such a value: finite, and not absurdly far.
    pub(crate) fn is_sane(self) -> bool {
        match self {
            Self::Angle(_) | Self::Length(_) => self.number().is_some_and(is_sane),
            Self::Turn(_) => true,
            Self::Place(place) => place.is_sane(),
        }
    }
}

impl Kind {
    /// Whether the joint moves by itself or by another.
    pub fn moves(self) -> bool {
        self != Self::Fixed
    }

    /// The value of not having moved; `None` for a joint that never moves.
    pub(crate) fn zero(self) -> Option<JointValue> {
        match self {
            Self::Fixed => None,
            Self::Turning { .. } | Self::Continuous { .. } => Some(JointValue::Angle(Radians::default())),
            Self::Sliding { .. } => Some(JointValue::Length(Metres::default())),
            Self::Ball { .. } => Some(JointValue::Turn(Turn::NONE)),
            Self::Free => Some(JointValue::Place(Place::default())),
        }
    }

    /// Whether `value` is of the sort this joint has.
    pub(crate) fn takes(self, value: JointValue) -> bool {
        self.zero().is_some_and(|zero| core::mem::discriminant(&zero) == core::mem::discriminant(&value))
    }
}

/// A robot: a tree of parts. Every part but one hangs on another by one joint.
///
/// [`crate::Builder`] makes one, and so do the readers of files.
#[derive(Debug, Clone, PartialEq)]
pub struct Robot {
    pub(crate) name: Option<String>,
    pub(crate) parts: Vec<Part>,
    pub(crate) joints: Vec<Joint>,
    /// The joints with each after the one its parent hangs on, and every part's place in the end.
    pub(crate) order: Vec<JointIndex>,
    pub(crate) root: PartIndex,
}

impl Robot {
    /// Its name; `None` where the file gives it none.
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// Its parts.
    pub fn parts(&self) -> &[Part] {
        &self.parts
    }

    /// Its joints.
    pub fn joints(&self) -> &[Joint] {
        &self.joints
    }

    /// The part that hangs on none: all places are seen from it.
    pub const fn root(&self) -> PartIndex {
        self.root
    }

    /// The part with this name.
    pub fn part(&self, name: &str) -> Option<PartIndex> {
        position(&self.parts, |part| part.name.as_deref() == Some(name))
    }

    /// The joint with this name.
    pub fn joint(&self, name: &str) -> Option<JointIndex> {
        position(&self.joints, |joint| joint.name.as_deref() == Some(name))
    }
}

fn position<T, Of>(list: &[T], is_it: impl FnMut(&T) -> bool) -> Option<Index<Of, u16>> {
    let there = list.iter().position(is_it)?;
    u16::try_from(there).ok().map(Index::new)
}
