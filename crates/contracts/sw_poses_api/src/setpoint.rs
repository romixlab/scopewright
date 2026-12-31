//! Where a joint is told to go: a second track beside the one that measures it.

#[cfg(feature = "std")]
use crate::NumberPickOwned;
use crate::{NumberPick, PoseAmount, PoseUnit, ROBOT_NAME_MAX, Sense};
use sw_api_types::SourceRef;
#[cfg(feature = "std")]
use sw_api_types::SourceRefOwned;
use ww_api::prelude::*;
use ww_si::Count;
use ww_si::units::Code;

/// The setpoint of a bound joint: a number of a track that tells where the joint is meant to be.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct Setpoint<'i> {
    /// The joint, by its name in the robot file. The pose set binds it.
    pub joint: MaxLen<&'i str, ROBOT_NAME_MAX>,
    /// The track, by the role of its device and its path there.
    pub source: SourceRef<'i>,
    /// Which number of an item it is.
    pub number: NumberPick<'i>,
    /// How the number becomes the value of the joint. `None`: as the measured number does.
    pub scale: Option<JointScale>,
}

/// How a number becomes the value of a joint: `sign x number x unit / ratio + zero`.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq))]
pub struct JointScale {
    /// What the number counts in, for a track that does not say its unit. `None`: as the track says.
    pub unit: Option<PoseUnit>,
    /// How many counts of an encoder make one turn, for a number in counts.
    pub counts_per_turn: Option<Count<Code, u32>>,
    /// Turns of the motor for one turn of the joint. Above 0.
    pub ratio: f64,
    /// Whether the joint moves against the number.
    pub sense: Sense,
    /// The value of the joint where the number is 0.
    pub zero: PoseAmount,
}
