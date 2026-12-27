//! A test bench over a span of play.
// TODO(SCR-13): none of it yet.

use crate::area::{EntriesArea, Reply};
use crate::stage::TrackHost;
use crate::track::Track;
use sw_api_types::TimeRange;
use sw_script_api::BenchReportOwned;
use sw_session_host::refused_unbuilt;
use wire_weaver::CallContext;
use ww_si::Millis;

/// The bench run of a project.
#[derive(Debug, Default)]
pub(crate) struct Bench;

impl Bench {
    /// Stops it.
    #[expect(clippy::unused_self, reason = "TODO(SCR-13): none runs yet")]
    pub(crate) const fn stop(&self) {}
}

/// Runs the entries of `span` against the devices while a new recording is made.
#[expect(clippy::unused_async, reason = "TODO(SCR-13): it waits for the recording to start")]
pub(crate) async fn start<H: TrackHost>(
    _area: &EntriesArea<'_, H>,
    _cx: &CallContext,
    _span: TimeRange,
    _late_max: Millis<u32>,
) -> Reply<()> {
    refused_unbuilt!("scripts.entries.bench", Some("`scripts.entries.run` runs one entry now."))
}

/// How the last bench run of the project of `track` went, or goes.
pub(crate) const fn report(_track: &Track) -> Option<BenchReportOwned> {
    None
}
