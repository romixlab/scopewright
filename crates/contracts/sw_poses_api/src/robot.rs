//! What a robot of the project has: its joints, their kinds and limits.

use crate::{JointValue, POSE_WHY_MAX, ROBOT_NAME_MAX};
use ww_api::prelude::*;
use ww_si::units::Item;
use ww_si::{Count, IndexFrom1};

/// Most joints one page tells of.
pub const ROBOT_PAGE_MAX: usize = 64;
/// Most remarks on a robot file one page tells.
pub const ROBOT_NOTES_MAX: usize = 16;

/// Some joints of a robot, and what its file left open.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct RobotPage<'i> {
    /// Its name.
    pub name: MaxLen<&'i str, ROBOT_NAME_MAX>,
    /// How many parts it has.
    pub parts: Count<Item, u16>,
    /// The joints of this page.
    pub joints: MaxLen<RefVec<'i, RobotJoint<'i>>, ROBOT_PAGE_MAX>,
    /// The number of the next joint; `None` after the last.
    pub next: Option<IndexFrom1<Item, u16>>,
    /// What of the file was not read, such as a mesh that is not in the project.
    pub notes: MaxLen<RefVec<'i, RobotNote<'i>>, ROBOT_NOTES_MAX>,
}

/// A joint of a robot.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct RobotJoint<'i> {
    /// Its number in the file, 1 the first.
    pub number: IndexFrom1<Item, u16>,
    /// Its name.
    pub name: MaxLen<&'i str, ROBOT_NAME_MAX>,
    /// How it moves.
    pub kind: JointKind,
    /// The least value it may have; `None` without a limit.
    pub least: Option<JointValue>,
    /// The most.
    pub most: Option<JointValue>,
    /// Whether the pose set binds it.
    pub is_bound: bool,
    /// Whether it follows another joint, so that it needs no binding.
    pub follows: bool,
}

/// How a joint moves.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum JointKind {
    /// Not at all.
    Fixed,
    /// It turns: its value is an angle.
    Turning,
    /// It slides: its value is a length.
    Sliding,
    /// Several ways at once, which no single number moves: a ball, or free.
    Several,
}

/// Something about a robot file.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct RobotNote<'i> {
    /// What, with its line.
    pub text: MaxLen<&'i str, POSE_WHY_MAX>,
}
