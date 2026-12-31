//! An operator on a series track (TL-283): a series made sample by sample from another. Taking one channel of it is the
//! first; a split of a track is that operator once per channel.

use crate::JobId;
use sw_api_types::{TimeRange, TrackRef};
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
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum Operator {
    /// One channel, as it is, by its number from 0.
    Channel(Index<Item, u32>),
}

/// How an operator's track is made: its operator and its label.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct OperatorSettings<'i> {
    /// What it makes of the samples.
    pub operator: Operator,
    /// The track's label, its lane's title: "Mic · channel 1". `None`: the input's label and "channel" with its number
    /// from 1.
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
        matches!(self.operator, Operator::Unknown(_)).then_some("an operator of a later version")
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
    /// Its series track, of the input's element and rate, added with the result's run. Its `tape` is the result's own
    /// run, which `session.tapes.list` does not list.
    pub output: TrackRef,
}
