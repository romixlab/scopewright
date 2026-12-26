//! What follows a run: its lines and how it goes, as events.

use crate::lock::locked;
use crate::run::Run;
use core::fmt;
use core::future::poll_fn;
use core::task::Poll;
use std::sync::Arc;
use sw_api_types::SessionTime;
use sw_script_api::{LINES_PAGE_MAX, ScriptRunEventOwned};
use wire_weaver::call::BoxFuture;
use ww_si::units::Line;
use ww_si::{Index, Nanos};

/// Shortest time between two events that tell how a run goes, in nanoseconds; its end is told at once.
pub(crate) const TOLD_EVERY: i64 = 200_000_000;

/// The events of one run.
pub struct Follow {
    run: Arc<Run>,
    /// The version last told; 0 before the first, and no run has that version.
    told: u64,
    /// Ready once the next change may be told.
    quiet: Option<BoxFuture<'static, ()>>,
    next: Index<Line, u32>,
    /// Lines taken and not told yet, the last first.
    lines: Vec<ScriptRunEventOwned>,
}

impl Follow {
    /// From the first line on.
    pub(crate) fn new(run: Arc<Run>) -> Self {
        Self {
            run,
            told: 0,
            quiet: None,
            next: Index::new(0),
            lines: Vec::new(),
        }
    }

    /// The next event; `None` once the run ended and all is told.
    pub async fn next(&mut self) -> Option<ScriptRunEventOwned> {
        poll_fn(|cx| {
            if let Some(line) = self.lines.pop() {
                return Poll::Ready(Some(line));
            }
            let mut shown = locked(&self.run.shown);
            // the run first: who follows it takes the lines after that as its lines
            let limit = u16::try_from(LINES_PAGE_MAX).unwrap_or(u16::MAX);
            let page = (self.told > 0).then(|| shown.output.page(self.next, limit));
            if let Some(page) = page
                && let Some(last) = page.lines.last()
            {
                self.next = Index::new(last.line.get().saturating_add(1));
                self.lines = page.lines.into_inner().into_iter().rev().map(ScriptRunEventOwned::Printed).collect();
                return Poll::Ready(self.lines.pop());
            }
            // the end is told at once
            self.quiet.take_if(|quiet| shown.ended.is_some() || quiet.as_mut().poll(cx).is_ready());
            if self.told < shown.version && self.quiet.is_none() {
                self.told = shown.version;
                let now = self.run.time.now().raw();
                let until = SessionTime::new(Nanos::new(now.saturating_add(TOLD_EVERY)));
                self.quiet = Some(self.run.time.sleep_until(until));
                return Poll::Ready(Some(ScriptRunEventOwned::Info(self.run.info(&shown))));
            }
            if shown.ended.is_some() {
                return Poll::Ready(None);
            }
            shown.wake(cx.waker());
            Poll::Pending
        })
        .await
    }
}

impl fmt::Debug for Follow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Follow")
            .field("run", &self.run.id)
            .field("next", &self.next)
            .finish_non_exhaustive()
    }
}
