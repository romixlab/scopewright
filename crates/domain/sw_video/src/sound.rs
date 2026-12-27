//! The sound of a film of the screen: what the playhead passed, read again from the recorded data.

use sw_api_types::{SessionTime, TrackId};
use sw_picture_api::video::{ClipSpan, Speed};
use ww_si::Count;
use ww_si::units::Sample;

/// Which lane is heard from a moment of the film on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Heard {
    /// The moment.
    pub from: ClipSpan,
    /// Where the playhead stood.
    pub playhead: SessionTime,
    /// How it moved: only [Speed::RECORDED] is heard.
    pub speed: Speed,
    /// The lane that sounds; `None` while playback stands or is muted.
    pub lane: Option<TrackId>,
}

/// Why a stretch of sound is not there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SoundLost {
    /// The lane is gone or cannot be read.
    Unread(String),
}

impl core::fmt::Display for SoundLost {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Unread(why) => write!(f, "the lane's sound was not read: {why}"),
        }
    }
}

impl core::error::Error for SoundLost {}

/// The lanes of a project as sound.
pub trait LaneSounds: Send {
    /// The next `count` samples of each channel of `lane` from `from` on: 48 kHz, left and right by turns, silence in a gap.
    ///
    /// # Errors
    ///
    /// [SoundLost] when the lane cannot be read.
    fn samples(&mut self, lane: TrackId, from: SessionTime, count: Count<Sample, u32>) -> Result<Vec<f32>, SoundLost>;
}

/// The sound of a film between two of its moments, after `notes`: 48 kHz, left and right by turns.
///
/// # Errors
///
/// [SoundLost] when a lane cannot be read.
// TODO(PLAT-82): place each note's stretch at its sample, silence elsewhere
pub fn heard(_notes: &[Heard], _span: [ClipSpan; 2], _lanes: &mut dyn LaneSounds) -> Result<Vec<f32>, SoundLost> {
    Err(SoundLost::Unread("this version films without sound".to_owned()))
}
