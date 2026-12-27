//! Entries over a span: what starts with it and what is put back at its end.
// TODO(SCR-13): play passes over a stretch yet and says so.

use crate::engine::Left;
use crate::stage::TrackHost;
use crate::track::Track;
use std::sync::Arc;

/// The stretches of a project that play is in.
#[derive(Debug, Default)]
pub(crate) struct Stretches;

impl Stretches {
    /// Forgets them: their runs were stopped.
    #[expect(clippy::unused_self, reason = "TODO(SCR-13): play enters none yet")]
    pub(crate) const fn stop(&self) {}
}

/// Ends the run of a stretch that was left, then puts back what it changed of the tiles.
#[expect(clippy::unused_async, reason = "TODO(SCR-13): it waits for the run to end")]
pub(crate) async fn leave<H: TrackHost>(host: &Arc<H>, session: &Arc<H::Session>, _track: &Arc<Track>, left: Left) {
    host.tour_ended(session, left.entry);
}
