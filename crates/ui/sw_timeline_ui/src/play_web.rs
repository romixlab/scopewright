//! Playback in the web build.

use std::collections::BTreeSet;
use std::sync::Arc;
use sw_api_types::TrackId;

/// The web build plays no sound: eventfull's player reads and plays on threads of its own.
#[derive(Default)]
pub(crate) struct Playback;

impl Playback {
    /// No file ever plays.
    pub(crate) const fn plays(&self) -> bool {
        false
    }

    pub(crate) const fn stop(&mut self) {}

    /// Nothing plays while a card records.
    pub(crate) const fn heard_by_a_card(&self) -> bool {
        false
    }

    /// No track plays.
    pub(crate) const fn played_without(&self) -> Option<Arc<BTreeSet<TrackId>>> {
        None
    }

    /// No sound device is opened, so none fails.
    pub(crate) const fn fault(&self) -> Option<&str> {
        None
    }
}
