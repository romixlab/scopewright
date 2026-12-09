//! The Who track: one span per act on hardware, with its actor and approver.

use std::collections::VecDeque;
use sw_api_types::{ActViewOwned, ActorId, TimeRange};

/// Most acts one Who track keeps; past it the oldest act goes and is counted in [WhoTrack::dropped].
pub const ACTS_MAX: usize = 4096;

/// The acts of one tape, oldest first.
#[derive(Debug, Default)]
pub struct WhoTrack {
    acts: VecDeque<ActViewOwned>,
    dropped: u64,
}

impl WhoTrack {
    /// Adds `act`, dropping the oldest act when the track is full. Returns the act's index on the track.
    pub fn push(&mut self, act: ActViewOwned) -> u64 {
        if self.acts.len() >= ACTS_MAX {
            self.acts.pop_front();
            self.dropped += 1;
        }
        self.acts.push_back(act);
        self.dropped + self.acts.len() as u64 - 1
    }

    /// The acts that overlap `range`, of `actor` when given, the first `limit` of them.
    pub fn acts(&self, range: TimeRange, actor: Option<ActorId>, limit: usize) -> impl Iterator<Item = &ActViewOwned> {
        self.acts
            .iter()
            .filter(move |act| act.span.start < range.end && range.start <= act.span.end)
            .filter(move |act| actor.is_none_or(|actor| act.actor == actor))
            .take(limit)
    }

    /// How many acts the track holds.
    pub fn len(&self) -> usize {
        self.acts.len()
    }

    /// Whether the track holds no act.
    pub fn is_empty(&self) -> bool {
        self.acts.is_empty()
    }

    /// How many acts went to keep the track within [ACTS_MAX].
    pub fn dropped(&self) -> u64 {
        self.dropped
    }
}
