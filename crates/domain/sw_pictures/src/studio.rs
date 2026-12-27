//! What the app gave to take pictures and make films with, and the films being made.

use crate::pictures::Photographer;
use crate::videos::{Films, Videographer};
use crate::voices_wanted::{VoiceWanted, Voices};
use std::sync::{Arc, Mutex};
use sw_devices::VoiceSource;
use sw_session_host::lock::locked;
use sw_video::{ClipReader, Clips, FileReader};

/// What an app takes pictures and makes films with: one for all its sessions.
pub struct Studio {
    /// The app that takes the pictures of its windows, once it said so (AI-33).
    photographer: Mutex<Option<Arc<dyn Photographer>>>,
    /// The app that films its windows and draws films, once it said so (PLAT-82).
    videographer: Mutex<Option<Arc<dyn Videographer>>>,
    /// The clips of the app.
    pub(crate) clips: Clips,
    /// Reads the frames of a clip.
    clip_reader: Mutex<Arc<dyn ClipReader>>,
    /// The films being made (PLAT-82).
    pub(crate) films: Films,
    /// The sound cards a film's voice can come from, and the films that wait for one (PLAT-82).
    pub(crate) voices: Voices,
}

impl Default for Studio {
    fn default() -> Self {
        Self {
            photographer: Mutex::default(),
            videographer: Mutex::default(),
            clips: Clips::default(),
            clip_reader: Mutex::new(Arc::new(FileReader)),
            films: Films::default(),
            voices: Voices::default(),
        }
    }
}

impl Studio {
    /// Takes the pictures through `photographer` from now on (AI-33).
    pub fn use_photographer(&self, photographer: Arc<dyn Photographer>) {
        *locked(&self.photographer) = Some(photographer);
    }

    /// Makes the films through `videographer` from now on (PLAT-82).
    pub fn use_videographer(&self, videographer: Arc<dyn Videographer>) {
        *locked(&self.videographer) = Some(videographer);
    }

    /// Reads the frames of the clips through `reader`; without a call, out of their files.
    pub fn use_clip_reader(&self, reader: Arc<dyn ClipReader>) {
        *locked(&self.clip_reader) = reader;
    }

    /// Lets films take a voice from the sound cards of `voices` (PLAT-82).
    pub fn use_voices(&self, voices: Arc<dyn VoiceSource>) {
        self.voices.take_from(voices);
    }

    /// The clips of the app, for the window that shows how they stand.
    pub fn clips(&self) -> Clips {
        self.clips.clone()
    }

    /// The sound cards a voice can come from, once the app gave them.
    pub fn voices(&self) -> Option<Arc<dyn VoiceSource>> {
        self.voices.source()
    }

    /// The films that wait for the person to pick a microphone, oldest first. Each call was allowed before.
    pub fn voices_wanted(&self) -> Vec<VoiceWanted> {
        self.voices.wanted()
    }

    pub(crate) fn photographer(&self) -> Option<Arc<dyn Photographer>> {
        locked(&self.photographer).clone()
    }

    pub(crate) fn videographer(&self) -> Option<Arc<dyn Videographer>> {
        locked(&self.videographer).clone()
    }

    pub(crate) fn clip_reader(&self) -> Arc<dyn ClipReader> {
        locked(&self.clip_reader).clone()
    }
}
