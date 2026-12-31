//! What the Packets panels that are about to open show.
//!
//! A panel opens as any view of a track does, by its kind and its track. Its filter goes another way: the command that
//! opens the panel leaves it here, and the panel that opens on that track takes it.

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};
use sw_api_types::TrackRef;

/// Most filters that wait for their panel; past them the oldest is dropped, and its panel shows every packet.
const WAITING_MAX: usize = 32;

/// What a panel shows as it opens.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Asked {
    /// The filter in force.
    pub filter: String,
    /// It asks the person for the filter of a lane: its filter line takes the keyboard.
    pub asks: bool,
}

/// What waits for the panels that are about to open.
#[derive(Debug, Default)]
pub struct Panels(Mutex<VecDeque<(TrackRef, Asked)>>);

impl Panels {
    /// Leaves `asked` for the next panel that opens on `track`.
    pub fn leave(&self, track: TrackRef, asked: Asked) {
        let mut waiting = self.waiting();
        if waiting.len() >= WAITING_MAX {
            waiting.pop_front();
        }
        waiting.push_back((track, asked));
    }

    /// Takes back `asked`, left for a panel on `track` that did not open.
    pub fn take_back(&self, track: TrackRef, asked: &Asked) {
        let mut waiting = self.waiting();
        if let Some(at) = waiting.iter().rposition(|(on, left)| *on == track && left == asked) {
            waiting.remove(at);
        }
    }

    /// What was left first for a panel on `track`, which takes it as it opens.
    pub fn take(&self, track: TrackRef) -> Option<Asked> {
        let mut waiting = self.waiting();
        let at = waiting.iter().position(|(on, _)| *on == track)?;
        waiting.remove(at).map(|(_, asked)| asked)
    }

    /// Each change is one call on the list, so what a panic left is whole.
    fn waiting(&self) -> MutexGuard<'_, VecDeque<(TrackRef, Asked)>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
