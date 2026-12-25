//! `session.jobs`: the long commands of the caller's session that run in the background, such as a spectrogram
//! (TL-10).

use super::Reply;
use crate::process::Process;
use std::sync::Arc;
use sw_session_api::{JOBS_MAX, JobId, JobInfoOwned, SessionError};
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;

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
        #[cfg(not(target_arch = "wasm32"))]
        if crate::saving::uncancellable(&session, job) {
            return Err(crate::saving::busy());
        }
        if session.work.jobs().cancel(job) {
            Ok(())
        } else {
            Err(CallError::Api(SessionError::UnknownJob))
        }
    }
}
