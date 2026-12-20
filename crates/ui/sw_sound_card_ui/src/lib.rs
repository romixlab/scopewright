//! The sound card view: an input's notices, the format it records and the setup of its inputs on the hardware.
//!
//! The [SoundCardPanel] drives the sound card of one role through the session's commands as calls of eventfull's
//! `AudioInputApi`: it shows what the card says before and while it records (a gain or mute the system applies,
//! another program holding it, the privacy setting, the same device's output limiting its rates, what a recording
//! told), sets the format a recording asks for and keeps how the person set up each input. The [SoundCardWidget] puts
//! it in a tab, opened from the device view as the dedicated view of `AudioInputApi`.

mod form;
mod panel;
mod request;
mod widget;

pub use panel::SoundCardPanel;
pub use widget::{AUDIO_INPUT_CRATE, AUDIO_INPUT_TRAIT, SOUND_CARD, SoundCardWidget};
