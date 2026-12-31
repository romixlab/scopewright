//! What moves a joint, and what turns the base: a number of a track, and how it is meant.

use crate::{POSE_FIELD_MAX, ROBOT_NAME_MAX};
use sw_api_types::SourceRef;
#[cfg(feature = "std")]
use sw_api_types::SourceRefOwned;
use ww_api::prelude::*;
use ww_si::units::{Channel, Code};
use ww_si::{Count, Index};

/// Most numbers an orientation is made of.
pub const TURN_NUMBERS_MAX: usize = 4;

/// A joint bound to a number of a track: `sign x number x unit / ratio + zero` is its value.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct JointBinding<'i> {
    /// The joint, by its name in the robot file.
    pub joint: MaxLen<&'i str, ROBOT_NAME_MAX>,
    /// The track, by the role of its device and its path there. Of several recordings, the one that holds the time counts.
    pub source: SourceRef<'i>,
    /// Which number of an item it is.
    pub number: NumberPick<'i>,
    /// What the number counts in, for a track that does not say its unit. `None`: as the track says.
    pub unit: Option<PoseUnit>,
    /// How many counts of an encoder make one turn, for a number in counts.
    pub counts_per_turn: Option<Count<Code, u32>>,
    /// Turns of the motor for one turn of the joint: 9 for a gear of 9 to 1, 1 without a gear. Above 0.
    pub ratio: f64,
    /// Whether the joint moves against the number.
    pub sense: Sense,
    /// The value of the joint where the number is 0.
    pub zero: PoseAmount,
}

/// Which number of an item is meant.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq, Hash), ww_repr = unib32)]
pub enum NumberPick<'i> {
    /// The one number the item is.
    Whole,
    /// The field of this name: "msg.angle".
    Field(MaxLen<&'i str, POSE_FIELD_MAX>),
    /// The channel of a series, 0 the first, as the track names them.
    Channel(Index<Channel, u16>),
}

/// Whether a joint moves with its number or against it.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum Sense {
    /// More is more.
    With,
    /// More is less: a sign of -1.
    Against,
}

/// What an angle or a length counts in.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = unib32)]
pub enum PoseUnit {
    /// Radians, `rad`.
    Radian,
    /// Thousandths of a radian, `mrad`.
    Milliradian,
    /// Degrees, `deg`.
    Degree,
    /// Whole turns, `rev`.
    Turn,
    /// Counts of an encoder, `count`; the binding says how many make a turn.
    Count,
    /// Metres, `m`.
    Metre,
    /// Centimetres, `cm`.
    Centimetre,
    /// Millimetres, `mm`.
    Millimetre,
    /// Inches, `in`.
    Inch,
}

/// An angle or a length as a person writes it.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq))]
pub struct PoseAmount {
    /// How many of the unit.
    pub number: f64,
    /// The unit; never counts.
    pub unit: PoseUnit,
}

/// The base of a robot bound to a track of an orientation, with how its numbers are meant.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct BaseBinding<'i> {
    /// The track, by the role of its device and its path there.
    pub source: SourceRef<'i>,
    /// Which numbers of an item, in the order `order` names them.
    pub numbers: TurnNumbers<'i>,
    /// What the numbers are.
    pub order: TurnOrder,
    /// What angles count in, for a track that does not say its unit. `None`: as the track says. No unit for a quaternion.
    pub unit: Option<PoseUnit>,
    /// Which way the orientation leads.
    pub direction: TurnDirection,
    /// Which way Z points in the world of the numbers.
    pub world: WorldUp,
    /// How the sensor sits on the base; `None` where its axes are those of the base.
    pub mounting: Option<Mounting>,
}

/// The numbers of an item that make an orientation.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq, Hash), ww_repr = unib32)]
pub enum TurnNumbers<'i> {
    /// The fields of these names.
    Fields(MaxLen<RefVec<'i, FieldName<'i>>, TURN_NUMBERS_MAX>),
    /// As many channels of a series as there are numbers, from this one on, 0 the first.
    ChannelsFrom(Index<Channel, u16>),
}

/// The name of a field of an item.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq, Hash))]
pub struct FieldName<'i>(pub MaxLen<&'i str, POSE_FIELD_MAX>);

/// What the numbers of an orientation are, in their order.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = unib32)]
pub enum TurnOrder {
    /// A quaternion, its w first.
    Wxyz,
    /// A quaternion, its w last.
    Xyzw,
    /// Three angles about axes that stay where they are. Roll, pitch, yaw of a robot file is X, Y, Z.
    Fixed {
        /// The axis of the first angle.
        first: TurnAxis,
        /// The axis of the second; not that of the first.
        second: TurnAxis,
        /// The axis of the third; not that of the second.
        third: TurnAxis,
    },
    /// Three angles about axes that turn along.
    Moving {
        /// The axis of the first angle.
        first: TurnAxis,
        /// The axis of the second; not that of the first.
        second: TurnAxis,
        /// The axis of the third; not that of the second.
        third: TurnAxis,
    },
}

/// An axis to turn about.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum TurnAxis {
    /// Forward, in a robot file.
    X,
    /// To the left.
    Y,
    /// Up.
    Z,
}

/// Which way an orientation leads.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum TurnDirection {
    /// It turns what the body sees into the world.
    BodyToWorld,
    /// It turns what the world sees into the body.
    WorldToBody,
}

/// Which way Z points in a world.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum WorldUp {
    /// Up, as in a robot file.
    ZUp,
    /// Down, as north, east, down.
    ZDown,
}

/// How a sensor sits on the base: turned from the axes of the base about X, then Y, then Z, which stay where they are. A sensor
/// whose own Z points down on a level robot has a roll of half a turn.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq))]
pub struct Mounting {
    /// About X.
    pub roll: PoseAmount,
    /// About Y.
    pub pitch: PoseAmount,
    /// About Z.
    pub yaw: PoseAmount,
}
