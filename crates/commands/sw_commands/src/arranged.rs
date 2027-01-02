//! The edits of how the lanes are arranged, as an open timeline takes them (TL-389).

use crate::Commands;
use sw_api_types::SessionId;
use sw_lane_split::{Edits, LaneEdit, Made};

/// What commands change of the lanes of each project, for the timelines that are open.
#[derive(Default)]
pub(crate) struct Lanes {
    /// The lanes chosen for split tracks (TL-381).
    pub(crate) splits: Made<SessionId>,
    /// The edits of how the lanes are arranged (TL-389).
    pub(crate) arranged: Edits<SessionId>,
}

impl Lanes {
    /// Forgets the project `of`, which closed.
    pub(crate) fn forget(&self, of: SessionId) {
        self.splits.forget(of);
        self.arranged.forget(of);
    }
}

impl Commands {
    /// Another number after each edit of how lanes are arranged, in any session.
    pub fn lanes_arranged(&self) -> u64 {
        self.process.lanes.arranged.revision()
    }

    /// The edits of the lanes of the session shown after `seen`, an earlier [Self::lanes_arranged], for a timeline to make in
    /// its layout, and that number now.
    pub fn arranged_since(&self, seen: u64) -> (u64, Vec<LaneEdit>) {
        self.process.lanes.arranged.since(self.focused(), seen)
    }
}
