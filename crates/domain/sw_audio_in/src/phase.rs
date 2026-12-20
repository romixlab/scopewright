//! Which of the panel's seven states holds, from what the card said and the readings the panel keeps.

use crate::read::{Reach, Readings};
use eventfull_audio_in::{NoticeOwned, StopCauseOwned};

/// The panel's state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// No device is connected under the role: its settings wait for it.
    NoCard,
    /// The card is there and can record.
    Idle,
    /// A probe the person asked for runs.
    Probing,
    /// A stream of the card runs.
    Recording,
    /// The last stream stopped by itself (the device went away, the system took it, a call failed); its readings stay.
    Stopped,
    /// What the card says keeps a recording from starting.
    Blocked,
}

impl Phase {
    /// What the card and the panel's kept readings say: `probing` while a probe the person asked for waits, `kept` the
    /// readings of the card's last stream, kept past the card's going away.
    pub fn of(reach: &Reach, kept: Option<&Readings>, probing: bool) -> Self {
        let faulted = kept.is_some_and(stopped_by_itself);
        match reach {
            Reach::Absent if faulted => Self::Stopped,
            Reach::Absent => Self::NoCard,
            Reach::Up(_) if kept.is_some_and(Readings::running) => Self::Recording,
            Reach::Up(_) if probing => Self::Probing,
            Reach::Up(card) if card.notices.iter().any(NoticeOwned::blocks) => Self::Blocked,
            Reach::Up(_) if faulted => Self::Stopped,
            Reach::Up(_) => Self::Idle,
        }
    }

    /// The word of its badge.
    pub fn word(self) -> &'static str {
        match self {
            Self::NoCard => "not connected",
            Self::Idle => "idle",
            Self::Probing => "probing",
            Self::Recording => "recording",
            Self::Stopped => "stopped",
            Self::Blocked => "blocked",
        }
    }
}

/// Whether the stream of `readings` stopped by itself, not by its caller.
pub fn stopped_by_itself(readings: &Readings) -> bool {
    let stopped = readings.counters.as_ref().and_then(|counters| counters.stopped.as_ref());
    stopped.is_some_and(|cause| !matches!(cause, StopCauseOwned::Caller))
}
