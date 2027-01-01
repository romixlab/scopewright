//! A second pose of the same robot beside the measured one, and how far the two are apart.

#[cfg(feature = "std")]
use crate::PoseMomentOwned;
use crate::{JointValue, POSE_JOINTS_MAX, POSE_NAME_MAX, PoseMoment, ROBOT_NAME_MAX};
use sw_api_types::{RunId, SessionTime, TimeRange};
use ww_api::prelude::*;
use ww_si::Count;
use ww_si::units::Item;

/// Most recordings one answer lists.
pub const POSE_RUNS_MAX: usize = 64;
/// Longest name of a recording, in bytes.
pub const POSE_RUN_NAME_MAX: usize = 128;
/// Most samples a search for the largest error reads.
pub const WORST_ITEMS_MAX: Count<Item, u32> = Count::new(2_000_000);

/// What the measured pose is compared with.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum GhostOf {
    /// Where the joints are told to go. A joint without a setpoint stands as it is measured.
    Setpoint,
    /// The same robot in another recording, at the same time after its start.
    Run {
        /// The recording whose times are given and whose pose is the measured one.
        shown: RunId,
        /// The one to compare it with.
        other: RunId,
    },
}

/// The recordings that hold tracks of a pose set.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct PoseRuns<'i> {
    /// Each, by its start, at most [POSE_RUNS_MAX].
    pub runs: MaxLen<RefVec<'i, PoseRun<'i>>, POSE_RUNS_MAX>,
    /// How many more there are.
    pub left_out: Count<Item, u32>,
}

/// A recording that holds tracks of a pose set.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct PoseRun<'i> {
    /// Which it is.
    pub run: RunId,
    /// The name of its file, else of its tape; empty where it has neither.
    pub name: MaxLen<&'i str, POSE_RUN_NAME_MAX>,
    /// When it started: a ghost of another recording is at the same time after this.
    pub start: SessionTime,
    /// How many of the bound joints it holds a track of.
    pub joints: Count<Item, u16>,
}

/// The second pose at a time, and how far the measured one is from it.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct GhostMoment<'i> {
    /// The second pose. That of another recording is told with its own times.
    pub pose: PoseMoment<'i>,
    /// How far each joint is off; those without a setpoint, or without a value on either side, are left out.
    pub errors: MaxLen<RefVec<'i, JointError<'i>>, POSE_JOINTS_MAX>,
    /// The joints furthest off.
    pub worst: WorstJoints<'i>,
}

/// How far a joint is from where the second pose has it.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct JointError<'i> {
    /// The joint.
    pub joint: MaxLen<&'i str, ROBOT_NAME_MAX>,
    /// Its measured value less the other one. A joint that turns without an end is at most half a turn off.
    pub off: JointValue,
}

/// The joints furthest off. An angle and a length do not compare, so there is one of each.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct WorstJoints<'i> {
    /// Of those that turn; `None` where none has an error.
    pub turning: Option<JointError<'i>>,
    /// Of those that slide.
    pub sliding: Option<JointError<'i>>,
}

/// What to search for the largest error.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct WorstSearch<'i> {
    /// The pose set.
    pub name: MaxLen<&'i str, POSE_NAME_MAX>,
    /// What the measured pose is compared with.
    pub against: GhostOf,
    /// Where to look; `None` for the whole session.
    pub range: Option<TimeRange>,
    /// The joints to look at; empty for all of them.
    pub joints: MaxLen<RefVec<'i, JointName<'i>>, POSE_JOINTS_MAX>,
}

/// The name of a joint.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq, Hash))]
pub struct JointName<'i>(pub MaxLen<&'i str, ROBOT_NAME_MAX>);

/// The moments of the largest errors.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct WorstMoments<'i> {
    /// Of the joints that turn; `None` where none has both values anywhere in the range.
    pub turning: Option<WorstMoment<'i>>,
    /// Of those that slide.
    pub sliding: Option<WorstMoment<'i>>,
    /// How many samples were read for it.
    pub samples: Count<Item, u32>,
}

/// The moment of the largest error of a kind.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct WorstMoment<'i> {
    /// The first time the error is that large.
    pub at: SessionTime,
    /// The joint and its error then.
    pub error: JointError<'i>,
}
