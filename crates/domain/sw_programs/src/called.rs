//! One call of a menu entry (DATA-26): the program started, called once and ended.

use crate::served::failed;
use crate::start::{Ground, Host, StartFailed, Wanted, until_stopped};
use eventfull_call_api::CallDoneOwned;
use eventfull_call_host::CallFailed;
use eventfull_module_host::ShownReport;
use futures_lite::future::{block_on, or, pending};
use std::sync::Arc;
use sw_modules::{CallRun, CallUndone};
use tokio::sync::watch;

impl Host {
    /// Makes the call `run` of the program `wanted`, the one the call was checked for, and waits for its end. The permission is
    /// read again here. The call is sent once, whatever comes of it.
    pub(crate) fn call(&self, wanted: Wanted<'_>, run: CallRun<'_>) -> Result<CallDoneOwned, CallUndone> {
        let CallRun { by, stopping, agreed, on_report } = run;
        let ground = self.ground(wanted, (by, Arc::clone(&stopping)));
        let Ground { room, list, handle, stopped } = ground.map_err(|error| match error {
            StartFailed::Stopped => CallUndone::Failed(CallFailed::Cancelled { sent: false }),
            error @ StartFailed::Failed(_) => CallUndone::NotStarted(failed(wanted.file, error)),
        })?;
        let (tell, reports) = watch::channel(None);
        let caller = self.caller.clone();
        let work = async move {
            let report = move |report: ShownReport| drop(tell.send_replace(Some(report)));
            let answer = caller.call(&list, agreed, until_stopped(stopped), report).await;
            // its place is free once the program ended
            drop(room);
            answer
        };
        let answer = block_on(or(handle.spawn(work), tell_reports(reports, on_report)));
        let answer = answer.map_err(|error| CallUndone::Lost(Box::new(error)))?;
        answer.map_err(|error| match error {
            CallFailed::Cancelled { sent: true } if !stopping() => CallUndone::Withdrawn,
            error => CallUndone::Failed(error),
        })
    }
}

/// Tells `on_report` the newest of `reports`, and never ends.
async fn tell_reports<T>(mut reports: watch::Receiver<Option<ShownReport>>, on_report: &mut dyn FnMut(ShownReport)) -> T {
    while reports.changed().await.is_ok() {
        let report = reports.borrow_and_update().clone();
        if let Some(report) = report {
            on_report(report);
        }
    }
    pending().await
}
