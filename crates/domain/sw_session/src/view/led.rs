//! Whether a timeline goes where the shared view is moved: without one, a move shows nobody anything, and its answer says so.

use super::View;
use std::sync::Arc;

/// A timeline goes where the view it came from is moved, for as long as this is kept.
#[derive(Debug)]
#[must_use = "the timeline counts only while this is kept"]
pub struct Led {
    /// Counted by the view, never read.
    _of: Arc<()>,
}

impl View {
    /// Notes that a timeline goes where this view is moved, until the answer is dropped.
    pub fn lead_timeline(&self) -> Led {
        Led { _of: Arc::clone(&self.led) }
    }

    /// Whether a timeline goes where this view is moved.
    pub fn has_timeline(&self) -> bool {
        Arc::strong_count(&self.led) > 1
    }
}
