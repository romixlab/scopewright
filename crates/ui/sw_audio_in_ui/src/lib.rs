//! The audio input panel: one sound card's input, bound to a role, as the view of eventfull's `AudioInputApi`.
//!
//! The [`AudioInPanel`] reads the card of its role and, while it records, its levels, counters and clock, all over the
//! session's commands through the gate (crate `sw_audio_in`), so an agent sees and does the same. It draws them in
//! five folds, after the design of 20 Dec 2026: the input, the probe, the recording settings, the recording and the
//! notices. Its settings, gain, mute, probe, Record and Stop go back as calls. [`draw`] draws a [View] alone, for a
//! picture of each state. The [`AudioInWidget`] puts the panel in a tab, opened from the device view as the dedicated
//! view of `AudioInputApi`. The [`TakeToasts`] are a window's: they tell of every input's take, its panel open or not.

mod details;
mod gain;
mod hardware;
mod header;
mod input;
mod look;
mod meters;
mod notices;
mod numbers;
mod panel;
mod parts;
mod place;
mod probe;
mod recording;
mod settings;
mod system;
mod take;
mod toasts;
mod trouble;
mod view;
mod widget;

pub use panel::AudioInPanel;
pub use parts::SoundParts;
pub use system::Page;
pub use toasts::TakeToasts;
pub use view::{Asked, Form, View, draw};
pub use widget::{AUDIO_INPUT, AUDIO_INPUT_CRATE, AUDIO_INPUT_TRAIT, AudioInWidget, is_input_of, was_drawn};
