//! `session.jobs`: the long commands of the caller's session that run in the background, such as a spectrogram
//! (TL-10).

use super::Reply;
use crate::process::Process;
use std::sync::Arc;
use sw_session_api::{JOBS_MAX, JobId, JobInfoOwned, SessionError};
use sw_session_host::calls::connection;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;

/// Why a job goes on that its caller may not stop.
const NOT_YOURS: &str = "another began this job: an agent or a script cancels its own, a person any";

/// The `jobs` level of `session`, as [Commands](crate::Commands) serves it.
pub struct JobsLevel<'a> {
    process: &'a Arc<Process>,
}

impl<'a> JobsLevel<'a> {
    pub(super) fn new(process: &'a Arc<Process>) -> Self {
        Self { process }
    }
}

impl sw_session_api::jobs::Jobs for JobsLevel<'_> {
    async fn list(&self, cx: &CallContext) -> Reply<MaxLen<Vec<JobInfoOwned>, JOBS_MAX>> {
        let session = self.process.session(cx)?;
        let jobs = session.work.jobs().list().cloned().collect();
        Ok(MaxLen::new(jobs).expect("the session keeps at most JOBS_MAX"))
    }

    async fn one(&self, cx: &CallContext, job: JobId) -> Reply<JobInfoOwned> {
        let session = self.process.session(cx)?;
        session.work.jobs().get(job).cloned().ok_or(CallError::Api(SessionError::UnknownJob))
    }

    async fn cancel(&self, cx: &CallContext, job: JobId) -> Reply<()> {
        let session = self.process.session(cx)?;
        let actor = session.work.jobs().get(job).map(|job| job.actor);
        let actor = actor.ok_or(CallError::Api(SessionError::UnknownJob))?;
        if !self.process.actors.may_stop_work(connection(cx), actor) {
            return Err(Error::denied(NOT_YOURS.to_owned()).into());
        }
        #[cfg(not(target_arch = "wasm32"))]
        if crate::store_jobs::uncancellable(&session, job) {
            return Err(crate::store_jobs::busy());
        }
        if session.work.jobs().cancel(job) {
            Ok(())
        } else {
            Err(CallError::Api(SessionError::UnknownJob))
        }
    }
}
