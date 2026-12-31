//! `session.logic`: captures of a device's logic analyzer as digital lanes (LA-1).
//!
//! An analyzer is named as `session.sources` names what its device serves: `logic`. The settings are those of the device's
//! own interface, `ww_logic_analyzer`, so what a device can do needs no words of the app's.

use crate::{JobId, SessionError};
use sw_api_types::{SourceRef, TrackId};
use ww_api::prelude::*;
use ww_logic_analyzer::{CaptureConfig, LaCapabilities, StreamConfig};
use ww_si::Index;
use ww_si::units::Channel;

/// Most analyzers listed.
pub const ANALYZERS_MAX: usize = 32;
/// Longest name of a row of a digital lane, in bytes.
pub const ROW_NAME_MAX: usize = 32;
/// Most rows of a project with a name of their own.
pub const ROWS_NAMED_MAX: usize = 1_024;

/// The logic analyzers of the devices the caller's session has.
#[ww_trait(local = "Logic")]
pub trait LogicApi {
    /// The analyzers, by the role of their device and their path in its API.
    #[effect(read)]
    fn analyzers() -> Result<MaxLen<RefVec<'i, SourceRef<'i>>, ANALYZERS_MAX>, SessionError>;

    /// The channels of `analyzer`, its rates, its memory and its triggers.
    #[effect(read)]
    fn capabilities(analyzer: SourceRef<'i>) -> Result<LaCapabilities<'i>, SessionError>;

    /// Captures as `config` says: arms the analyzer, waits for the trigger, reads the samples out and shows them as one
    /// lane of the channels, a row each, with the place of the trigger beside them. The answer comes once the analyzer is
    /// armed; the rest is a job, whose phase tells how far it is. `session.jobs.cancel` stops it and keeps nothing. An
    /// undo takes a capture back.
    ///
    /// The lane is the source `<analyzer>:<channels>` of the device, such as `logic:0-3`, for
    /// `session.sources.attach_lines`.
    ///
    /// # Errors
    ///
    /// [SessionError::TooManyLevels] for more samples and channels than a capture holds, [SessionError::AnalyzerBusy] while
    /// another capture runs on it, an invalid argument with the reason for settings the analyzer does not take.
    #[effect(edit, job)]
    fn capture(analyzer: SourceRef<'i>, config: CaptureConfig<'i>) -> Result<JobId, SessionError>;

    /// Records the channels of `config` without an end, until `session.jobs.cancel` stops it. The lane shows while it
    /// grows, and the recording stays.
    #[effect(edit, job)]
    fn stream(analyzer: SourceRef<'i>, config: StreamConfig<'i>) -> Result<JobId, SessionError>;

    /// Calls the row of a digital lane that shows `channel` of `track`, from 0, by `name`, in every capture on the lane.
    /// Without a name the row goes back to the one its capture gives it, or stays with that. The name is kept with the
    /// project, and an undo takes it back. The device is not told.
    ///
    /// # Errors
    ///
    /// [SessionError::Lookup] for a track that is not there, [SessionError::Limit] past [ROWS_NAMED_MAX] rows, an invalid
    /// argument with the reason for a track without levels, a channel it does not have and a blank name.
    #[effect(edit)]
    fn name_row(track: TrackId, channel: Index<Channel, u16>, name: Option<MaxLen<&'i str, ROW_NAME_MAX>>) -> Result<(), SessionError>;
}

#[cfg(feature = "local")]
pub use crate::local::{Logic, LogicDyn};
