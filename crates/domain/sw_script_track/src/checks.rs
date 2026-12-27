//! Entries that check a recording without playing it.
// TODO(SCR-13): none of it yet.

use crate::area::{EntriesArea, Reply};
use crate::stage::TrackHost;
use std::sync::Arc;
use sw_api_types::TimeRange;
use sw_script_api::ChecksOwned;
use sw_session_host::refused_unbuilt;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_si::Count;

/// The checks of a project that run.
#[derive(Debug, Default)]
pub(crate) struct CheckRuns;

impl CheckRuns {
    /// Stops them.
    #[expect(clippy::unused_self, reason = "TODO(SCR-13): none runs yet")]
    pub(crate) const fn stop(&self) {}
}

/// Runs the checks of the caller's project, or those within `span`. It answers once they started.
#[expect(clippy::unused_async, reason = "TODO(SCR-13): it waits for the checks to start")]
pub(crate) async fn verify<H: TrackHost>(_area: &EntriesArea<'_, H>, _cx: &CallContext, _span: Option<TimeRange>) -> Reply<()> {
    refused_unbuilt!("scripts.entries.verify", None)
}

/// The checks of `session` and what each found last.
pub fn found<H: TrackHost>(_host: &Arc<H>, _session: &H::Session) -> ChecksOwned {
    ChecksOwned { checks: MaxLen::default(), running: Count::new(0) }
}
