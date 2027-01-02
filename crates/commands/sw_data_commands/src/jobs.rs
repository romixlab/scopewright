//! The jobs of `data` that copy files between the project and this PC: how one begins, tells how far it is, and ends.

use crate::filled::Reply;
use crate::host::DataSession;
use std::sync::Arc;
use sw_api_types::{LimitError, OutcomeOwned, REASON_MAX};
use sw_calls::Binding;
use sw_data_api::{DataError, DiskError};
use sw_jobs::{Ended, Stop};
use sw_session_api::{ChangeKind, JOBS_MAX, JobId};
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::Permille;

/// The name of the job's thread, run through [Tasks::blocking](sw_session_host::Tasks::blocking).
const OUT_TASK: &str = "sw-data-out";

pub(crate) fn disk(why: DiskError) -> DataError {
    DataError::Disk { why }
}

/// Why a job did not do all it was to do.
#[derive(Debug)]
pub(crate) enum Unfinished {
    /// It was stopped.
    Stopped,
    /// It failed, for this reason.
    Failed(String),
}

/// Runs `work` as a job of `actor` for the call of `command`, which says it does `phase`; it hears whether to stop, and tells
/// how far it is. As it ends, an act says so where it was `left` to run: no undo takes back what was written.
pub(crate) fn start(
    session: &Arc<impl DataSession>,
    (command, phase): (&'static str, &'static str),
    (actor, left): (sw_api_types::ActorId, Option<Binding>),
    work: impl FnOnce(&Stop, &dyn Fn(Permille<u16>)) -> Result<(), Unfinished> + Send + 'static,
) -> Reply<JobId> {
    let Ok((job, stop)) = session.work().jobs().start(command, actor, phase) else {
        let max = u32::try_from(JOBS_MAX).expect("JOBS_MAX fits a u32");
        return Err(CallError::Api(DataError::Limit { limit: LimitError::TooMany { max } }));
    };
    let task = Arc::clone(session);
    let run = Box::new(move || {
        let told = core::cell::Cell::new(Permille::new(0));
        let tell = |done: Permille<u16>| {
            if told.replace(done) != done {
                task.work().jobs().progress(job, done, phase);
                task.tell(ChangeKind::Jobs);
            }
        };
        let written = work(&stop, &tell);
        if let Some(left) = left {
            let outcome = match &written {
                Err(Unfinished::Stopped) => OutcomeOwned::Cancelled,
                Err(Unfinished::Failed(why)) => OutcomeOwned::Failed {
                    error: MaxLen::new(sw_actors::clipped(why, REASON_MAX)).expect("clipped to REASON_MAX"),
                },
                Ok(()) => OutcomeOwned::Ok,
            };
            task.record_act(left.act(None, command, task.clock().now(), outcome));
        }
        task.work().jobs().end(
            job,
            match &written {
                Err(Unfinished::Stopped) => Ended::Cancelled,
                Err(Unfinished::Failed(why)) => Ended::Failed(why),
                Ok(()) => Ended::Done,
            },
        );
        task.tell(ChangeKind::Jobs);
    });
    if session.tasks().blocking(OUT_TASK, run).is_err() {
        session.work().jobs().end(job, Ended::Failed("no task started"));
        session.tell(ChangeKind::Jobs);
        return Err(CallError::Api(disk(DiskError::Io)));
    }
    session.tell(ChangeKind::Jobs);
    Ok(job)
}
