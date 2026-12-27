//! The microphone of a film (PLAT-82): a card opened for the person's voice, which goes into no project.

use super::{SoundError, SoundOpened};

/// A sound card a voice can come from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VoiceCard {
    /// Its device key, [SOUND_KEY_PREFIX](super::SOUND_KEY_PREFIX) and its id.
    pub key: String,
    /// What the system calls it.
    pub name: String,
    /// A recording of a project has it: the voice is then read from there.
    pub is_recorded: bool,
}

/// A card opened for a voice.
pub enum VoiceOpened {
    /// Its stream, not yet started.
    Stream(SoundOpened),
    /// A recording of a project has the card, and its take holds the voice.
    Recorded,
}

/// The cards a voice can come from. Nothing listens before [VoiceSource::open].
pub trait VoiceSource: Send + Sync {
    /// The cards of this PC, by name.
    fn cards(&self) -> Vec<VoiceCard>;

    /// Opens the card `key`; the drop of its stream closes it.
    ///
    /// # Errors
    ///
    /// [SoundError] when the card is gone, held or denied.
    fn open(&self, key: &str) -> Result<VoiceOpened, SoundError>;
}
