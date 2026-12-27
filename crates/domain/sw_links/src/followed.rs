//! The link followed last, for the session's timeline (AI-28): beside what the shared view holds, it moves the playhead
//! and lights the target for a moment.

use super::{LinkHost, Spot};
use sw_api_types::{SessionId, SessionTime, TargetOwned, ViewStateOwned};
use sw_track_reads::TrackHost as _;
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
    /// When it was followed; `None` for one that waits until a timeline takes it.
    at: Option<SessionTime>,
}

impl Followed {
    pub(super) fn new(target: &TargetOwned, spot: &Spot, at: SessionTime) -> Self {
        Self { target: target.clone(), playhead: spot.moment(), at: Some(at) }
    }

    /// The place of `range`, for the timeline whenever it is next on screen.
    pub(super) fn waiting(target: TargetOwned, playhead: Option<SessionTime>) -> Self {
        Self { target, playhead, at: None }
    }
}

/// Takes the link followed last in `session`, once, for a timeline that stands where `read`, the shared view, says.
/// `None` too while `read` is from before the click.
pub fn take_followed(host: &impl LinkHost, session: SessionId, read: &ViewStateOwned) -> Option<Followed> {
    let now = host.session(session)?.clock().now();
    let mut links = host.links();
    let followed = links.followed.get(&session)?;
    let is_read = followed.playhead.is_none() || followed.playhead == read.cursors.playhead;
    let is_late = followed.at.is_some_and(|at| now.raw().saturating_sub(at.raw()) > WAIT.get());
    if !is_read && !is_late {
        return None;
    }
    links.followed.remove(&session).filter(|_| !is_late)
}
