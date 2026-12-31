//! Why a command of pose sets did nothing.

use crate::POSE_WHY_MAX;
use sw_api_types::{LimitError, LookupError};
use ww_api::prelude::*;
use ww_si::IndexFrom1;
use ww_si::units::{Char, Line};

/// Why a command of pose sets did nothing.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum PoseError<'i> {
    /// Something named is not there.
    Lookup {
        /// What was not found.
        lookup: LookupError,
    },
    /// The request is beyond a limit.
    Limit {
        /// The limit passed.
        limit: LimitError,
    },
    /// The project has no pose set of that name.
    NoSet,
    /// A pose set of that name is there.
    Taken,
    /// No pose set can have that name.
    BadName {
        /// Why.
        why: MaxLen<&'i str, POSE_WHY_MAX>,
    },
    /// The robot file does not read.
    NoRobot {
        /// Why.
        why: MaxLen<&'i str, POSE_WHY_MAX>,
    },
    /// The robot has no joint or part of that name.
    NotInRobot,
    /// The pose set does not bind that joint, or has no such arrow or path.
    NotBound,
    /// The binding does not fit.
    BadBinding {
        /// Why.
        why: MaxLen<&'i str, POSE_WHY_MAX>,
    },
    /// The text is no pose set.
    BadText {
        /// The line, 1 the first.
        line: IndexFrom1<Line, u32>,
        /// The character in it, 1 the first.
        column: IndexFrom1<Char, u32>,
        /// Why.
        why: MaxLen<&'i str, POSE_WHY_MAX>,
    },
    /// The project does not take it, or it changed meanwhile.
    NotKept {
        /// Why.
        why: MaxLen<&'i str, POSE_WHY_MAX>,
    },
    /// No time was given and the timeline has no playhead.
    NoPlayhead,
}
ww_api::api_error!(PoseError<'i>);
#[cfg(feature = "std")]
ww_api::api_error!(PoseErrorOwned);

#[cfg(feature = "std")]
impl core::fmt::Display for PoseErrorOwned {
    // spirit-level: allow(function-complexity) one sentence per variant, a split would scatter them
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Lookup { lookup } => lookup.fmt(f),
            Self::Limit { limit } => limit.fmt(f),
            Self::NoSet => f.write_str("the project has no pose set of that name: poses.list lists them"),
            Self::Taken => f.write_str("a pose set of that name is there already"),
            Self::BadName { why } => write!(f, "no pose set can have that name: {}", why.as_str()),
            Self::NoRobot { why } => write!(f, "the robot file does not read: {}", why.as_str()),
            Self::NotInRobot => f.write_str("the robot has nothing of that name: poses.robot lists its joints"),
            Self::NotBound => f.write_str("the pose set binds nothing there"),
            Self::BadBinding { why } => write!(f, "the binding does not fit: {}", why.as_str()),
            Self::BadText { line, column, why } => {
                write!(f, "line {}, character {}: {}", line.get(), column.get(), why.as_str())
            }
            Self::NotKept { why } => write!(f, "nothing was changed: {}", why.as_str()),
            Self::NoPlayhead => f.write_str("the timeline has no playhead: give a time"),
            Self::Unknown(_) => f.write_str("no pose, for a reason this program does not know"),
        }
    }
}
