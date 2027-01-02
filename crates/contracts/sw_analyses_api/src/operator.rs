//! An operator on a series track (TL-283): a series made sample by sample from another, or from two. Taking one channel
//! of it is the first; a split of a track is that operator once per channel. The others compute: a product of two
//! tracks, the integral of one.

use crate::JobId;
use sw_api_types::{TimeRange, TrackId, TrackRef};
use ww_api::prelude::*;
use ww_si::units::{Item, Sample};
use ww_si::{Count, Index};

/// Most operator results a session keeps: a part per run of each lane (TL-244).
pub const OPERATORS_MAX: usize = 256;
/// Most channels `session.analyses.split` takes of one track.
pub const SPLIT_CHANNELS_MAX: usize = 64;
/// Longest label of an operator's track, in bytes.
pub const OPERATOR_LABEL_MAX: usize = 64;

/// What an operator makes of its input's samples.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq), ww_repr = u4)]
pub enum Operator {
    /// One channel, as it is, by its number from 0.
    Channel(Index<Item, u32>),
    /// The track and a second one. Of two tracks the second is read at the times of the first, straight between its
    /// samples; where it has a gap or does not reach, the result has a gap. Both measure the same quantity.
    Sum(TrackId),
    /// The track less a second one of the same quantity.
    Difference(TrackId),
    /// The track times a second one: volts and amperes give watts.
    Product(TrackId),
    /// The track by a second one: volts and amperes give ohms. A gap where the second is 0.
    Ratio(TrackId),
    /// The track times `factor`, and `offset` more.
    Scale {
        /// What each value is multiplied by.
        factor: f64,
        /// What is added after, in the track's unit.
        offset: f64,
    },
    /// The track's values without their sign.
    Absolute,
    /// The change from each sample to the next, per second.
    Derivative,
    /// The area under the track over time, in its unit times seconds: 0 at the first sample, and anew after each gap.
    Integral,
}

impl Operator {
    /// The second track it reads; `None` for an operator of one.
    #[must_use]
    pub const fn second(self) -> Option<TrackId> {
        match self {
            Self::Sum(second) | Self::Difference(second) | Self::Product(second) | Self::Ratio(second) => Some(second),
            _ => None,
        }
    }
}

/// How an operator's track is made: its operator and its label.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct OperatorSettings<'i> {
    /// What it makes of the samples.
    pub operator: Operator,
    /// The track's label, its lane's title: "Mic · channel 1". `None`: the input's label and what
    /// the operator makes of it, such as "channel" with its number from 1.
    pub label: Option<MaxLen<&'i str, OPERATOR_LABEL_MAX>>,
}

#[cfg(feature = "std")]
impl OperatorSettingsOwned {
    /// Why the settings are refused; `None` when they are taken. The channel is checked against the input when the
    /// operator begins.
    #[must_use]
    pub fn refused(&self) -> Option<&'static str> {
        if self.label.as_ref().is_some_and(|l| l.is_empty()) {
            return Some("the label is empty");
        }
        match self.operator {
            Operator::Scale { factor, offset } if !factor.is_finite() || !offset.is_finite() => {
                Some("the factor and the offset are numbers, neither infinite nor NaN")
            }
            Operator::Unknown(_) => Some("an operator of a later version"),
            _ => None,
        }
    }
}

/// An operator's track the session made: its input, its settings and the job that fills it.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct OperatorInfo<'i> {
    /// The series track it reads.
    pub input: TrackRef,
    /// Which of the operator result lanes of `input`'s track it is a part of (TL-249).
    pub lane: crate::ResultLane,
    /// Its operator and label.
    pub settings: OperatorSettings<'i>,
    /// The job that fills it: the channels of a split of one run share it. It runs as long as a recording it reads.
    /// `None` for a result found again in an opened project.
    pub job: Option<JobId>,
    /// Samples written so far.
    pub samples: Count<Sample, u64>,
    /// The span of session time it reads alone, a span analysis's (TL-255). `None` for one over every run whole.
    pub span: Option<TimeRange>,
    /// Its series track, of the input's rate, added with the result's run: of the input's element for a channel, else of
    /// 64-bit floats. Its `tape` is the result's own run, which `session.tapes.list` does not list.
    pub output: TrackRef,
    /// The second track it reads, in the run that is read beside `input`; `None` for an operator of one.
    #[default = None]
    pub second: Option<TrackRef>,
}
