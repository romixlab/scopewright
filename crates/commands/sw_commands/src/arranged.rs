//! The edits of how the lanes are arranged, as an open timeline takes them (TL-389).

use crate::Commands;
use sw_lane_split::LaneEdit;

impl Commands {
    /// Another number after each edit of how lanes are arranged, in any session.
    pub fn lanes_arranged(&self) -> u64 {
        self.process.arranged.revision()
    }

    /// The edits of the lanes of the session shown after `seen`, an earlier [Self::lanes_arranged], for a timeline to make in
    /// its layout, and that number now.
    pub fn arranged_since(&self, seen: u64) -> (u64, Vec<LaneEdit>) {
        self.process.arranged.since(self.focused(), seen)
    }
}
