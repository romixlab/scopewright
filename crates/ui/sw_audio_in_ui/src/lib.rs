//! What a sound card adds to the Record panel (REC-9 to REC-12), and the toasts over its takes.
//!
//! [`SoundParts`] is the panel's part for the sources that are sound cards: the gain, the mute and what stands on the
//! device itself in Set up, the technical details, and a line for each thing that harms a recording. It reads the card
//! of each role over the session's commands through the gate (crate `sw_audio_in`), so an agent sees and does the same,
//! and sends each change back as a call. The [`TakeToasts`] are a window's: they tell of every input's take, the panel
//! open or not. [`SettingsPage`] opens the system's settings page a blocked microphone needs.
//!
//! The audio input panel this crate held before is gone; [`old_tile_role`] finds its tile in a saved layout.

mod details;
mod gain;
mod hardware;
mod knobs;
mod look;
mod numbers;
mod parts;
mod system;
mod toasts;
mod trouble;
mod view;
mod widget;

pub use knobs::Knobs;
pub use parts::SoundParts;
/// What [SoundParts] calls on.
pub use sw_device_panels::PanelApi;
pub use system::SettingsPage;
pub use toasts::TakeToasts;
pub use widget::old_tile_role;
