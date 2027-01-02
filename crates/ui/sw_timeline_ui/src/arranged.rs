//! The edits that commands make of how the lanes are arranged (TL-389), taken into the layout of an open timeline: it holds one of
//! its own, and keeps that in the project once it changed.

use eventfull_timeline::widget::Timeline;
use eventfull_view::LayoutOwned;
use sw_capture::Captures;
use sw_commands::Commands;
use sw_lane_split::{Arranged, LaneEdit};

/// Most edits that wait for a track the timeline does not list yet: the oldest goes first.
const WAITING_MAX: usize = 256;

/// How far a timeline has taken the edits.
pub(crate) struct Taken {
    /// [Commands::lanes_arranged] when the layout last took the edits.
    seen: u64,
    /// The edits that name a track the timeline does not list yet.
    waiting: Vec<LaneEdit>,
}

impl Taken {
    /// None yet. Made before the layout of the project of `commands` is read, so no edit is missed.
    pub(crate) fn new(commands: &Commands) -> Self {
        Self { seen: commands.lanes_arranged(), waiting: Vec::new() }
    }

    /// Makes the edits since the last frame in `layout`, by the tracks that `timeline` shows of `captures`.
    pub(crate) fn take(&mut self, commands: &Commands, (captures, timeline): (&Captures, &Timeline), layout: &mut LayoutOwned) {
        let (now, new) = commands.arranged_since(self.seen);
        self.seen = now;
        self.waiting.extend(new);
        if self.waiting.is_empty() {
            return;
        }
        let lanes = Arranged::of(captures.store(), timeline.tracks(), captures.clock().key());
        self.waiting.retain(|edit| {
            let is_ready = edit.tracks().iter().all(|track| lanes.form(*track).is_some());
            if is_ready {
                lanes.apply(layout, edit);
            }
            !is_ready
        });
        let over = self.waiting.len().saturating_sub(WAITING_MAX);
        self.waiting.drain(..over);
    }
}
