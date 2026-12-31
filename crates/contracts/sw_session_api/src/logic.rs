//! `session.logic`: captures of a device's logic analyzer as digital lanes (LA-1).
//!
//! An analyzer is named as `session.sources` names what its device serves: `logic`. The settings are those of the device's
//! own interface, `ww_logic_analyzer`, so what a device can do needs no words of the app's.

use crate::{JobId, SessionError};
use sw_api_types::SourceRef;
use ww_api::prelude::*;
use ww_logic_analyzer::{CaptureConfig, LaCapabilities, StreamConfig};

/// Most analyzers listed.
pub const ANALYZERS_MAX: usize = 32;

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

    /// Records the channels of `config` without an end, until `session.jobs.cancel` stops it. This version answers that it
    /// is not supported.
    #[effect(edit, job)]
    fn stream(analyzer: SourceRef<'i>, config: StreamConfig<'i>) -> Result<JobId, SessionError>;
}

#[cfg(feature = "local")]
pub use crate::local::{Logic, LogicDyn};
