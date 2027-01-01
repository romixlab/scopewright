//! Who looks at a shared project, and where (SHR-3): see [crate::onlookers].

use core::time::Duration;
use sw_capture::{Tick, TickSpan, TrackId};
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
