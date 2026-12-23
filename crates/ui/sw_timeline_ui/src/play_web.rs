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

    /// No sound device is opened, so none fails.
    pub(crate) const fn fault(&self) -> Option<&str> {
        None
    }
}
