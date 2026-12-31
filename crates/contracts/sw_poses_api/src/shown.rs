//! What a robot shows of its tracks beside its pose: arrows of force and torque, one quantity as the colour of its parts, and the
//! path of a point (FILE-37).

#[cfg(feature = "std")]
use crate::NumberPickOwned;
use crate::{NoValue, NumberPick, POSE_JOINTS_MAX, PoseLength, ROBOT_NAME_MAX, Sense, Taken, TurnAxis};
#[cfg(feature = "std")]
use sw_api_types::SourceRefOwned;
use sw_api_types::{SessionSpan, SessionTime, SourceRef, TimeRange};
use ww_api::prelude::*;
use ww_si::prefix::One;
use ww_si::units::{Item, Newton, Torque};
use ww_si::{Count, Fixed};

/// A force in newtons.
pub type PoseForce = Fixed<Newton, One, f64>;
/// A torque in newton metres.
pub type PoseTorque = Fixed<Torque, One, f64>;

/// Most arrows one pose set binds.
pub const POSE_ARROWS_MAX: usize = 16;
/// Most lanes one arrow is made of.
pub const ARROW_LANES_MAX: usize = 3;
/// Longest unit a binding gives, in bytes.
pub const POSE_UNIT_MAX: usize = 16;
/// Longest name of the quantity that colours a robot, in bytes.
pub const QUANTITY_NAME_MAX: usize = 64;
/// Most points a path holds.
pub const TRACE_POINTS_MAX: usize = 1_000;
/// Most samples a path is read from.
pub const TRACE_ITEMS_MAX: Count<Item, u32> = Count::new(1_000_000);
/// The longest a path goes back.
pub const TRACE_SPAN_MAX: SessionSpan = SessionSpan::new(3_600_000_000_000);
/// How far a path goes back where nobody says: 5 seconds.
pub const TRACE_SPAN: SessionSpan = SessionSpan::new(5_000_000_000);

/// An arrow of a robot, bound to one to three lanes. A pose set holds one of each kind at a place.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct ArrowBinding<'i> {
    /// Where it stands.
    pub place: ArrowPlace<'i>,
    /// What it shows.
    pub shows: ArrowShows,
    /// The numbers it is made of, one for each axis at most. A torque has one lane, without an axis.
    pub lanes: MaxLen<RefVec<'i, ArrowLane<'i>>, ARROW_LANES_MAX>,
    /// What the numbers count in where their track does not say: "N", "mN", "Nm". Empty: as the track says.
    pub unit: MaxLen<&'i str, POSE_UNIT_MAX>,
}

/// Where an arrow stands.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum ArrowPlace<'i> {
    /// At this joint, on its axis. Its axes are those of the part the joint moves.
    Joint(MaxLen<&'i str, ROBOT_NAME_MAX>),
    /// At the origin of this part.
    Part(MaxLen<&'i str, ROBOT_NAME_MAX>),
}

/// What an arrow shows.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum ArrowShows {
    /// A force along the axes of its place, which turn with the robot.
    Force,
    /// A force along the axes of the world, which stay where they are.
    ForceInWorld,
    /// A torque about the axis of its joint.
    Torque,
}

/// One number of an arrow.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct ArrowLane<'i> {
    /// The axis it is along. `None`: that of the joint itself.
    pub axis: Option<TurnAxis>,
    /// The track, by the role of its device and its path there.
    pub source: SourceRef<'i>,
    /// Which number of an item it is.
    pub number: NumberPick<'i>,
    /// Whether it counts along the axis or against it.
    pub sense: Sense,
}

/// How long arrows are drawn.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq))]
pub struct ArrowScale {
    /// The length of the arrow of 1 N. Above 0.
    pub force: PoseLength,
    /// The radius of the turned arrow of 1 N·m. Above 0.
    pub torque: PoseLength,
}

/// One quantity as the colour of parts, such as the temperature of motors.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct ColourBinding<'i> {
    /// What it is: "temperature".
    pub name: MaxLen<&'i str, QUANTITY_NAME_MAX>,
    /// The value with the faintest colour, in the unit.
    pub low: f64,
    /// The value with the strongest colour, above the low one.
    pub high: f64,
    /// The unit of both ends: "°C". A track that says another one shows no value; one that says none is taken in this one.
    pub unit: MaxLen<&'i str, POSE_UNIT_MAX>,
    /// The parts it colours, each once.
    pub parts: MaxLen<RefVec<'i, ColourLane<'i>>, POSE_JOINTS_MAX>,
}

/// The number that colours a part.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct ColourLane<'i> {
    /// The part, by its name in the robot file.
    pub part: MaxLen<&'i str, ROBOT_NAME_MAX>,
    /// The track, by the role of its device and its path there.
    pub source: SourceRef<'i>,
    /// Which number of an item it is.
    pub number: NumberPick<'i>,
}

/// The point of a robot whose path is drawn.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct TraceBinding<'i> {
    /// The part it is on, by its name in the robot file.
    pub part: MaxLen<&'i str, ROBOT_NAME_MAX>,
    /// Where it is, in the frame of the part.
    pub point: PosePoint,
    /// How far back the path goes: above 0, at most [TRACE_SPAN_MAX].
    pub span: SessionSpan,
}

/// A point, or a way from one point to another.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq))]
pub struct PosePoint {
    /// Forward.
    pub x: PoseLength,
    /// To the left.
    pub y: PoseLength,
    /// Up.
    pub z: PoseLength,
}

/// The arrows of a pose set at a time.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct ArrowsAt<'i> {
    /// The time asked about.
    pub at: SessionTime,
    /// How long they are drawn.
    pub scale: ArrowScale,
    /// Each arrow, in the order of the pose set.
    pub arrows: MaxLen<RefVec<'i, ArrowAt<'i>>, POSE_ARROWS_MAX>,
}

/// An arrow at a time.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct ArrowAt<'i> {
    /// Where it stands.
    pub place: ArrowPlace<'i>,
    /// What it shows.
    pub shows: ArrowShows,
    /// Its value and its ends, or why it has none.
    pub state: ArrowState<'i>,
}

/// An arrow, or why there is none.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq), ww_repr = u4)]
pub enum ArrowState<'i> {
    /// Every lane has a value.
    Held {
        /// How large it is.
        value: ArrowValue,
        /// Where it begins, seen from the origin of the root part, which is turned as the base where that has a value.
        from: PosePoint,
        /// Where it ends, as long as the scale says. A torque turns about the line from `from` to `to`, counterclockwise as seen
        /// from `to`, and its radius is the length of that line.
        to: PosePoint,
        /// When the oldest of its numbers was taken, and the largest clock error.
        taken: Taken,
    },
    /// A lane has no value, which is not 0.
    NoValue {
        /// Why.
        why: NoValue,
    },
    /// It has a value, and nobody knows where its place is.
    NoPlace {
        /// The joint without a value that is on the way there.
        joint: MaxLen<&'i str, ROBOT_NAME_MAX>,
    },
}

/// How large an arrow is.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq), ww_repr = u4)]
pub enum ArrowValue {
    /// The size of a force, never below 0: the arrow says its direction.
    Force(PoseForce),
    /// A torque: above 0 counterclockwise about the axis of the joint.
    Torque(PoseTorque),
}

/// The colours of a pose set at a time.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct ColoursAt<'i> {
    /// The time asked about.
    pub at: SessionTime,
    /// The quantity, its two ends and its unit; the lanes stand in the pose set. `None` where it binds no colours.
    pub scale: Option<ColourScale<'i>>,
    /// Each part of it, in the order of the pose set.
    pub parts: MaxLen<RefVec<'i, ColourAt<'i>>, POSE_JOINTS_MAX>,
}

/// What the colours of a robot mean.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct ColourScale<'i> {
    /// What the quantity is.
    pub name: MaxLen<&'i str, QUANTITY_NAME_MAX>,
    /// The value with the faintest colour.
    pub low: f64,
    /// The value with the strongest colour.
    pub high: f64,
    /// The unit of both, and of every value.
    pub unit: MaxLen<&'i str, POSE_UNIT_MAX>,
}

/// The quantity of a part at a time.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct ColourAt<'i> {
    /// The part.
    pub part: MaxLen<&'i str, ROBOT_NAME_MAX>,
    /// Its value, or why it has none.
    pub state: ColourState,
}

/// The value that colours a part.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq), ww_repr = u4)]
pub enum ColourState {
    /// The last sample at or before the time.
    Held {
        /// The value, in the unit of the scale. One outside the ends stays as it is.
        value: f64,
        /// When the sample was taken and how well that is known.
        taken: Taken,
    },
    /// It has none, which is not 0.
    NoValue {
        /// Why.
        why: NoValue,
    },
}

/// The path of a point of a robot.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct TraceAt<'i> {
    /// Over which time.
    pub range: TimeRange,
    /// Its points in order of time, seen from the root part. The root part is not turned: the path turns with it.
    pub points: MaxLen<RefVec<'i, TracePoint>, TRACE_POINTS_MAX>,
    /// How many points it had before it was thinned.
    pub found: Count<Item, u32>,
    /// How many samples were read for it.
    pub samples: Count<Item, u32>,
    /// A joint on the way to the point that no track moves: there is no path then. Empty where each has one.
    pub unbound: MaxLen<&'i str, ROBOT_NAME_MAX>,
}

/// A point of a path.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq))]
pub struct TracePoint {
    /// When the robot was there.
    pub at: SessionTime,
    /// Where it was.
    pub point: PosePoint,
    /// Whether the path begins here, or begins again after a time without a value. No line leads here from the point before.
    pub is_start: bool,
}
