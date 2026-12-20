//! The loop's scenes: each records into a store of its own, its run open until the scene ends so the timeline shows
//! it as it was written.

mod bits;
mod sound;

use crate::DemoError;
pub(crate) use bits::Bits;
pub use bits::GPIO_LABEL;
pub(crate) use sound::{RECORDING, Sound};
use sw_capture::{Captures, TrackId};
use ww_si::Micros;

/// What the demo's store is told apart by, in place of a session's record id.
const RECORD: [u8; 16] = *b"scopewright-demo";

/// What tells the scene's run from other runs of its store.
const NONCE: u64 = 1;

/// A lane of the scene shown: its track, and what it draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lane {
    /// The lane's track in the scene's store.
    pub track: TrackId,
    /// What the lane draws.
    pub kind: LaneKind,
}

/// What a lane of the scene draws, which sets its height.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum LaneKind {
    /// The word on 8 bit rows: scenes 1 and 2.
    Bits,
    /// A sound: scene 3.
    Sound,
    /// The sound's spectrogram as a heat map: scene 3.
    Spectrogram,
}

/// The scene shown, and its store.
pub(crate) enum Scene {
    /// Bits and the deep zoom, scenes 1 and 2.
    Bits(Bits),
    /// Sound and its spectrogram, scene 3.
    Sound(Sound),
}

impl Scene {
    /// The scene's store.
    pub(crate) fn captures(&self) -> &Captures {
        match self {
            Self::Bits(bits) => &bits.captures,
            Self::Sound(sound) => &sound.captures,
        }
    }

    /// The scene's lanes, top to bottom.
    pub(crate) fn lanes(&self) -> Vec<Lane> {
        match self {
            Self::Bits(bits) => vec![Lane { track: bits.track, kind: LaneKind::Bits }],
            Self::Sound(sound) => {
                let heat = sound.spectrogram().map(|track| Lane { track, kind: LaneKind::Spectrogram });
                [Lane { track: sound.track, kind: LaneKind::Sound }].into_iter().chain(heat).collect()
            }
        }
    }

    /// Writes what the scene records up to `into` it.
    pub(crate) fn record(&mut self, into: Micros<u32>) -> Result<(), DemoError> {
        match self {
            Self::Bits(bits) => Ok(bits.record(into)?),
            Self::Sound(sound) => sound.record(into),
        }
    }
}
