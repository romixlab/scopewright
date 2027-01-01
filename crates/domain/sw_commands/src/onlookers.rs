//! Who looks at a shared project, and where: pointers, selections and the time shown, between the two ends of a link
//! (SHR-3).
//!
//! It is for the windows of this process alone and no part of the command API, so no agent and no script reads it. Nothing of
//! it is kept: a [Sharer](crate::Sharer) holds the newest of each person while the link lives. All times count from 1970, as
//! the sessions at the two ends have zeros of their own.

use core::time::Duration;
use sw_api_types::SessionId;
use sw_capture::{Tick, TickSpan, TrackId};
use sw_session_host::lock::locked;
use sw_share_api::{JoinId, ShareId};

/// Most lanes of a selection that are told.
pub const LOOK_LANES_MAX: usize = 32;

/// Where somebody looks. The default is nowhere.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Look {
    /// The pointer, while it is over the timeline.
    pub pointer: Option<Pointed>,
    /// What is selected.
    pub picked: Option<Picked>,
    /// The time the window shows; `None` while it follows somebody itself.
    pub shown: Option<TickSpan>,
}

/// Where a pointer is on the timeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pointed {
    /// The time under it.
    pub at: Tick,
    /// The track of the lane it is over.
    pub lane: Option<TrackId>,
}

/// A selection on the timeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picked {
    /// The time it covers.
    pub span: TickSpan,
    /// The tracks it covers, at most [LOOK_LANES_MAX]; empty where it covers all.
    pub lanes: Vec<TrackId>,
}

/// A link that has somebody at its other end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LinkEnd {
    /// A link of this PC: a guest looks.
    Own(ShareId),
    /// A link of another PC opened here: its owner or another guest looks.
    Opened(JoinId),
}

/// Somebody who looks at the project of a session from another PC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OnlookerId {
    /// Over which link.
    pub link: LinkEnd,
    /// The number on that link; 0 is its owner.
    pub person: u32,
}

/// Somebody who looks, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Onlooker {
    /// Who it is, as long as the link lives.
    pub id: OnlookerId,
    /// What it calls itself, checked as the names of guests are. Nothing proves it.
    pub name: String,
    /// How long ago it last told where it looks.
    pub still: Duration,
    /// Where it looks.
    pub look: Look,
}

impl crate::Commands {
    /// Tells the other ends of the links of `session` that this window looks at it so, in place of what was told before.
    pub fn tell_look(&self, session: SessionId, look: &Look) {
        let sharer = locked(&self.process.sharer).clone();
        if let Some(sharer) = sharer {
            sharer.look(session, look);
        }
    }

    /// Those at the other ends of the links of `session`, and where they look. Asked in every frame.
    pub fn onlookers(&self, session: SessionId) -> Vec<Onlooker> {
        let sharer = locked(&self.process.sharer).clone();
        sharer.map_or_else(Vec::new, |sharer| sharer.onlookers(session))
    }
}
