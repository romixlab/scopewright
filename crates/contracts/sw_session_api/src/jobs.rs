//! `session.jobs`: the long commands of the caller's session that run in the background.

use crate::{JOBS_MAX, JobId, JobInfo, SessionError};
use ww_api::prelude::*;

/// The jobs of the caller's session.
#[ww_trait(local = "Jobs")]
pub trait JobsApi {
    /// The session's jobs, running and recently ended, at most [JOBS_MAX].
    #[effect(read)]
    fn list() -> Result<MaxLen<RefVec<'i, JobInfo<'i>>, JOBS_MAX>, SessionError>;

    /// One job.
    #[effect(read)]
    fn one(job: JobId) -> Result<JobInfo<'i>, SessionError>;

    /// Cancels a job; a dropped connection never does. A person cancels any, an agent or a script its own and its scripts' alone.
    #[effect(edit)]
    fn cancel(job: JobId) -> Result<(), SessionError>;
}

/// `Jobs`, the level as an async trait, generated with the area's.
#[cfg(feature = "local")]
pub use crate::local::{Jobs, JobsDyn};
