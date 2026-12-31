//! Finding the binding of a joint from a move of it (FILE-33).

use crate::{JointBinding, NumberPick, PoseAmount, ROBOT_NAME_MAX};
#[cfg(feature = "std")]
use crate::{JointBindingOwned, NumberPickOwned};
#[cfg(feature = "std")]
use sw_api_types::SourceRefOwned;
use sw_api_types::{SessionTime, SourceRef, TimeRange};
use ww_api::prelude::*;
use ww_si::Count;
use ww_si::units::{Code, Item};

/// Most bindings one answer proposes.
pub const PROPOSALS_MAX: usize = 8;
/// Most numbers one answer names that changed in another way.
pub const OTHER_CHANGES_MAX: usize = 16;
/// Most other ratios one proposal names.
pub const OTHER_RATIOS_MAX: usize = 4;

/// A move of one joint, there and back, that was made while its tracks were recorded.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct MoveWanted<'i> {
    /// The joint that was moved, alone.
    pub joint: MaxLen<&'i str, ROBOT_NAME_MAX>,
    /// When: from just before the move to just after it came back.
    pub moved: TimeRange,
    /// A time in which nothing moved, to tell a move from noise. `None`: the noise is taken from the move itself.
    pub still: Option<TimeRange>,
    /// How far it was moved, seen from where it stood: below 0 where the value of the joint fell.
    pub by: PoseAmount,
    /// How well that is known.
    pub known: MoveKnown,
    /// The value of the joint before the move.
    pub stood: PoseAmount,
    /// How many counts of the encoder make one turn, where that is known.
    pub counts_per_turn: Option<Count<Code, u32>>,
}

/// How well the size of a move is known.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum MoveKnown {
    /// By eye, within 15 %: the ratio is the common gear that fits best.
    About,
    /// Measured, or from one end stop to the other, within 2 %.
    Exactly,
}

/// What a move says of the tracks.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct MoveFound<'i> {
    /// The bindings that fit, the surest first. None: nothing moved with the joint. Two: two tracks did.
    pub proposals: MaxLen<RefVec<'i, Proposal<'i>>, PROPOSALS_MAX>,
    /// How many more there are.
    pub left_out: Count<Item, u32>,
    /// Numbers that changed too, and not as a joint does.
    pub others: MaxLen<RefVec<'i, OtherChange<'i>>, OTHER_CHANGES_MAX>,
    /// How many more of those there are.
    pub others_left_out: Count<Item, u32>,
    /// How many numbers were looked at.
    pub looked_at: Count<Item, u32>,
    /// Whether the project has more numbers than one search looks at, so that some were not.
    pub is_cut: bool,
}

/// A binding that explains a move.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct Proposal<'i> {
    /// The binding, as `poses.bind` takes it.
    pub binding: JointBinding<'i>,
    /// How sure it is.
    pub sure: Sure,
    /// The number before the move.
    pub from: f64,
    /// The number farthest from that.
    pub to: f64,
    /// When it was there.
    pub far_at: SessionTime,
    /// The ratio as the move gives it, before a common gear was taken for it.
    pub measured_ratio: f64,
    /// Other common gears that the move allows.
    pub other_ratios: MaxLen<RefVec<'i, f64>, OTHER_RATIOS_MAX>,
    /// How many times larger than its noise the change is; `None` where the number has no noise.
    pub over_noise: Option<f64>,
    /// Whether the number came back to where it was.
    pub came_back: bool,
    /// Whether the track says no unit, so that the one in the binding is a guess.
    pub is_unit_guessed: bool,
    /// Whether nobody said how many counts make a turn. The joint then moves right, and how that is split between encoder and
    /// gear is a guess.
    pub are_counts_guessed: bool,
    /// Another joint that the pose set binds to this number already.
    pub bound_to: Option<MaxLen<&'i str, ROBOT_NAME_MAX>>,
}

/// How sure a proposal is.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum Sure {
    /// It is the only number that moved, far over its noise, its unit is known and one common gear fits.
    Sure,
    /// Another number moved too, or another gear fits as well.
    Likely,
    /// Its unit is not known, no common gear fits, or it did not come back.
    Guess,
}

/// A number that changed during the move, and not as a joint does.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct OtherChange<'i> {
    /// Its track.
    pub source: SourceRef<'i>,
    /// Which number of it.
    pub number: NumberPick<'i>,
    /// Why it is no position of the joint.
    pub why: OtherWhy,
}

/// Why a number that changed is no position of the joint.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum OtherWhy {
    /// It went to both sides of where it began, or back and forth, as a speed or a force does.
    BothWays,
    /// It did not come back, while others did.
    StayedAway,
    /// Its unit is not one that this joint takes, such as amperes or degrees a second.
    OtherUnit,
}
