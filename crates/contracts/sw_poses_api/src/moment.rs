//! The pose at a time.

use crate::{POSE_JOINTS_MAX, ROBOT_NAME_MAX};
use sw_api_types::{SessionSpan, SessionTime};
use ww_api::prelude::*;
use ww_si::prefix::One;
use ww_si::units::{Item, Meter, Radian};
use ww_si::{Count, Fixed, Nanos};

/// An angle in radians.
pub type PoseAngle = Fixed<Radian, One, f64>;
/// A length in metres.
pub type PoseLength = Fixed<Meter, One, f64>;

/// How a robot stands at a time.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct PoseMoment<'i> {
    /// The time asked about.
    pub at: SessionTime,
    /// The bound joints, in the order of the pose set.
    pub joints: MaxLen<RefVec<'i, JointAt<'i>>, POSE_JOINTS_MAX>,
    /// How the base is turned; `None` where the pose set does not bind it.
    pub base: Option<BaseAt>,
    /// The age of the oldest value in the pose; `None` where there is none.
    pub oldest: Option<SessionSpan>,
    /// How far the clocks of the values may be off the session's, the largest that is known; `None` where none is.
    pub clock_error: Option<Nanos<u64>>,
    /// How many values come from a clock that nobody knows the error of, such as one placed by the date of its file.
    pub unsure: Count<Item, u16>,
    /// Joints that move, are not bound and follow no other: what hangs on them has no known place.
    pub unbound: Count<Item, u16>,
}

/// A joint at a time.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct JointAt<'i> {
    /// Its name.
    pub joint: MaxLen<&'i str, ROBOT_NAME_MAX>,
    /// Its value, or why it has none.
    pub state: JointStateAt,
}

/// The value of a joint at a time.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq), ww_repr = u4)]
pub enum JointStateAt {
    /// The last sample at or before the time.
    Held {
        /// The value of the joint. One outside its limits stays as it is.
        value: JointValue,
        /// How far it is outside its limits: below 0 under the least, above 0 over the most. `None` within.
        beyond: Option<JointValue>,
        /// When the sample was taken and how well that is known.
        taken: Taken,
    },
    /// It has none, which is not 0.
    NoValue {
        /// Why.
        why: NoValue,
    },
}

/// A value of a joint.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq), ww_repr = u4)]
pub enum JointValue {
    /// Of one that turns.
    Angle(PoseAngle),
    /// Of one that slides.
    Length(PoseLength),
}

/// When a sample was taken.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct Taken {
    /// When, on the session's clock.
    pub since: SessionTime,
    /// How old it is at the time asked about.
    pub age: SessionSpan,
    /// How far its clock may be off the session's; `None` where nobody knows.
    pub clock_error: Option<Nanos<u64>>,
}

/// Why there is no value.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = unib32)]
pub enum NoValue {
    /// The project has no track of that role and path.
    NoTrack,
    /// The track has no such field or channel, or it is no number there.
    NoNumber,
    /// The first sample comes later.
    BeforeFirst,
    /// Samples are missing there.
    Gap,
    /// The recording ended before.
    Ended,
    /// The track does not read.
    Unreadable,
    /// The track does not say its unit and the pose set gives none.
    NoUnit,
    /// The track counts in another unit than the pose set says.
    OtherUnit,
    /// The number is no angle for a joint that turns, or no length for one that slides.
    WrongKind,
    /// The robot has no joint of that name, or one that does not move by one number.
    NoJoint,
    /// The number is infinite or larger than any robot has.
    Absurd,
    /// The quaternion has the length 0.
    ZeroLength,
}

/// How the base is turned at a time.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq), ww_repr = u4)]
pub enum BaseAt {
    /// The last sample at or before the time.
    Held {
        /// From the base to a world with Z up.
        turn: Quaternion,
        /// The length of the recorded quaternion, where it is off 1 by more than 1 %.
        odd_length: Option<f64>,
        /// When the sample was taken and how well that is known.
        taken: Taken,
    },
    /// Nobody knows.
    NoValue {
        /// Why.
        why: NoValue,
    },
}

/// A turn as a quaternion of length 1.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq))]
pub struct Quaternion {
    /// The cosine of half the angle.
    pub w: f64,
    /// Along X.
    pub x: f64,
    /// Along Y.
    pub y: f64,
    /// Along Z.
    pub z: f64,
}

/// Where a part of a robot is at a time.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq), ww_repr = u4)]
pub enum PartAt<'i> {
    /// There, seen from the origin of the root part, turned as the base is where the pose set binds it.
    Known {
        /// Forward.
        x: PoseLength,
        /// To the left.
        y: PoseLength,
        /// Up.
        z: PoseLength,
        /// How it is turned.
        turn: Quaternion,
    },
    /// A joint between the root and the part has no value.
    NoJoint {
        /// The first such joint.
        joint: MaxLen<&'i str, ROBOT_NAME_MAX>,
    },
    /// The base is bound and has no value.
    NoBase {
        /// Why.
        why: NoValue,
    },
}
