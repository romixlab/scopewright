//! Playback in the web build.

/// The web build plays no sound: eventfull's player reads and plays on threads of its own.
#[derive(Default)]
pub(crate) struct Playback;

impl Playback {
    /// No file ever plays.
    pub(crate) const fn plays(&self) -> bool {
        false
    }

    pub(crate) const fn stop(&mut self) {}

    /// No track plays, so none is left out.
    pub(crate) fn leave_out(&mut self, _tracks: std::collections::BTreeSet<sw_api_types::TrackId>) {}

    /// Nothing plays while a card records.
    pub(crate) const fn heard_by_a_card(&self) -> bool {
        false
    }

    /// No lane sounds.
    pub(crate) const fn heard(&self) -> Option<sw_api_types::TrackId> {
        None
    }

    /// No sound device is opened, so none fails.
    pub(crate) const fn fault(&self) -> Option<&str> {
        None
    }
}
