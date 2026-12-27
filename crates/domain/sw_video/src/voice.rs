//! The person's voice from a microphone, in step with the film.
//!
//! No card is open before [Voice::open] and none after the drop of the [Voice].

use sw_devices::{SoundError, VoiceOpened, VoiceSource};
use sw_picture_api::video::ClipSpan;
use ww_si::Percent;

/// Why there is no voice.
#[derive(Debug, Clone, PartialEq)]
pub enum VoiceLost {
    /// The card did not open.
    Card(SoundError),
    /// The card went away.
    Gone,
}

impl core::fmt::Display for VoiceLost {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Card(error) => write!(f, "{error}"),
            Self::Gone => f.write_str("the microphone is gone"),
        }
    }
}

impl core::error::Error for VoiceLost {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Card(error) => Some(error),
            Self::Gone => None,
        }
    }
}

/// A microphone that is open for a film.
pub struct Voice {
    card: VoiceOpened,
    is_muted: bool,
}

impl Voice {
    /// Opens the card `key` of `source`.
    ///
    /// # Errors
    ///
    /// [VoiceLost::Card] with why it did not open.
    pub fn open(source: &dyn VoiceSource, key: &str) -> Result<Self, VoiceLost> {
        let card = source.open(key).map_err(VoiceLost::Card)?;
        Ok(Self { card, is_muted: false })
    }

    /// Whether the voice is read from a recording of the project, as that has the card.
    pub fn is_recorded(&self) -> bool {
        matches!(self.card, VoiceOpened::Recorded)
    }

    /// Makes the voice silence from now on, or heard again.
    pub fn mute(&mut self, is_muted: bool) {
        self.is_muted = is_muted;
    }

    /// Whether it is muted.
    pub fn is_muted(&self) -> bool {
        self.is_muted
    }

    /// The loudest sample since the last call, against full scale.
    ///
    /// # Errors
    ///
    /// [VoiceLost::Gone] once the card went away.
    // TODO(PLAT-82): measure the blocks read
    pub fn level(&mut self) -> Result<Percent<u8>, VoiceLost> {
        Err(VoiceLost::Gone)
    }

    /// The voice up to the moment `until` of the film: 48 kHz, left and right by turns, stretched to the PC's clock.
    ///
    /// # Errors
    ///
    /// [VoiceLost::Gone] once the card went away; the film then goes on with silence.
    // TODO(PLAT-82): read the stream into a bounded ring and fit its clock
    pub fn until(&mut self, _until: ClipSpan) -> Result<Vec<f32>, VoiceLost> {
        Err(VoiceLost::Gone)
    }
}
