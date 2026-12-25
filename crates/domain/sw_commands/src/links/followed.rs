//! The link followed last, for the session's timeline (AI-28): beside what the shared view holds, it moves the playhead
//! and lights the target for a moment.

use super::Spot;
use crate::Commands;
use sw_api_types::{SessionId, SessionTime, TargetOwned, ViewStateOwned};
use sw_session_host::lock::locked;
use ww_si::Nanos;

/// How long a followed link waits for a timeline: one opened later does not jump by itself.
const WAIT: Nanos<i64> = Nanos::new(5_000_000_000);

/// A link that was followed to a place on the timeline.
#[derive(Debug, Clone, PartialEq)]
pub struct Followed {
    /// Where it leads.
    pub target: TargetOwned,
    /// Where the playhead goes: to a moment, not to a stretch of time.
    pub playhead: Option<SessionTime>,
    /// When it was followed.
    at: SessionTime,
}

impl Followed {
    pub(super) fn new(target: &TargetOwned, spot: &Spot, at: SessionTime) -> Self {
        Self { target: target.clone(), playhead: spot.moment(), at }
    }
}

impl Commands {
    /// Takes the link followed last in `session`, once, for a timeline that stands where `read`, the shared view, says.
    /// `None` too while `read` is from before the click.
    pub fn take_followed(&self, session: SessionId, read: &ViewStateOwned) -> Option<Followed> {
        let now = self.process.with_sessions(|sessions| sessions.get(session).map(|session| session.clock.now()))?;
        let mut links = locked(&self.process.links);
        let followed = links.followed.get(&session)?;
        let is_read = followed.playhead.is_none() || followed.playhead == read.cursors.playhead;
        let is_late = now.raw().saturating_sub(followed.at.raw()) > WAIT.get();
        if !is_read && !is_late {
            return None;
        }
        links.followed.remove(&session).filter(|_| !is_late)
    }
}
