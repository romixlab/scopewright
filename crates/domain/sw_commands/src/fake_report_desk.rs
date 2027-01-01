//! A report window without a window: it keeps what it is asked for and does none of it.

use crate::ports::reports::ReportAnswer;
use crate::ports::reports::ReportAsked;
use crate::ports::reports::ReportDesk;
use std::sync::{Arc, Mutex};
use sw_report_api::ReportError;
use sw_session_host::lock::locked;
use wire_weaver::call::BoxFuture;

/// The fake window.
#[derive(Default)]
pub struct FakeReportDesk {
    asked: Mutex<Vec<ReportAsked>>,
    refusal: Mutex<Option<ReportError>>,
}

impl FakeReportDesk {
    /// The receipt of every report sent through it.
    pub const RECEIPT: &str = "AB12CD34EF";

    /// A window nobody asked for anything yet.
    pub fn new() -> Arc<Self> {
        Arc::default()
    }

    /// Answers every ask with `why` from now on.
    pub fn refuse(&self, why: ReportError) {
        *locked(&self.refusal) = Some(why);
    }

    /// What it was asked for since the last call, those it refused too.
    pub fn take_asked(&self) -> Vec<ReportAsked> {
        std::mem::take(&mut *locked(&self.asked))
    }
}

impl ReportDesk for FakeReportDesk {
    fn ask(&self, asked: ReportAsked) -> BoxFuture<'static, Result<ReportAnswer, ReportError>> {
        let answer = match (*locked(&self.refusal), &asked) {
            (Some(why), _) => Err(why),
            (None, ReportAsked::Send) => Ok(ReportAnswer::Sent(Self::RECEIPT.to_owned())),
            (None, _) => Ok(ReportAnswer::Done),
        };
        locked(&self.asked).push(asked);
        Box::pin(async move { answer })
    }
}
