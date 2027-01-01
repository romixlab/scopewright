//! What a timeline needs of the shown session before its first frame: where its recordings lie, whether it is still
//! being opened, and its analyses.

use crate::commands::Commands;
use sw_api_types::{RunId, SessionTime, TrackRef};
use sw_session::RunsExtent;
use ww_si::Nanos;

impl Commands {
    /// Where the closed runs of the shown session start and end together, those of the projects it compares for a
    /// comparison (PLAT-32); `None` without one. The timeline opens on this span (PLAT-8).
    pub fn runs_span(&self) -> Option<(SessionTime, SessionTime)> {
        let session = self.shown();
        let tapes = session.tapes();
        if tapes.compares() {
            let (start, end) = tapes.attached_span().ok().flatten()?;
            return Some((SessionTime::new(Nanos::new(start.0)), SessionTime::new(Nanos::new(end.0))));
        }
        tapes.runs_span()
    }

    /// Where the runs of the shown session lie, those still written among them; `None` without one, as in a
    /// comparison, which has none of its own.
    pub fn runs_extent(&self) -> Option<RunsExtent> {
        self.shown().tapes().runs_extent()
    }

    /// Whether `run` lies on a tape of the shown session, or in a project it compares: an analysis' own run does not.
    pub fn is_on_tape(&self, run: RunId) -> bool {
        let session = self.shown();
        let tapes = session.tapes();
        tapes.run(run).is_some() || matches!(tapes.attached_run(run), Ok(Some(_)))
    }

    /// Whether an analysis of the shown session computed `track`, by steps that begin at a recording of it. A check can read
    /// such a lane (SCR-13).
    pub fn is_computed(&self, track: TrackRef) -> bool {
        let parts = crate::lane_checks::computed(&self.process, &self.shown());
        parts.iter().any(|part| part.output == track)
    }

    /// The names of the scripts and agents that fill tracks they made in the shown session now (SCR-1).
    pub fn track_writers(&self) -> Vec<String> {
        let fillers = self.shown().tapes().fillers();
        fillers.into_iter().filter_map(|actor| self.process.actors.name_of(actor)).collect()
    }

    /// Whether session `id` is still being opened: the empty session it takes the place of has not closed yet.
    pub fn opens(&self, id: sw_api_types::SessionId) -> bool {
        let session = self.process.with_sessions(|sessions| sessions.get(id).cloned());
        session.is_some_and(|session| session.opening.load(std::sync::atomic::Ordering::Acquire))
    }

    /// What the analyses of the shown session are now, read without a call: the first frame of a project opened tells
    /// of its results by it.
    pub fn known_analyses(&self) -> sw_jobs::Known {
        crate::session::known_analyses(&self.process, &self.shown())
    }
}
