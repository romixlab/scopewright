//! The person's side of a film (PLAT-82): the tool, the outline, the chip and the note of a clip that is ready.
//!
//! - [tool_button] and [ToolMenu]: the film tool of a window, with the [Microphone] that is off until it is switched on.
//! - [aim]: what a click or a drag of the tool films.
//! - [outline] and [chip]: a film that runs, in its window and in the bottom bar.
//! - [Notes]: a film that ended, and the question when the disk runs short.
//! - [VoiceQuestion]: an agent that wants the person's voice.
//!
//! It draws what it is given and answers what the person did. It knows no window of the app and calls no command: the app
//! does both. It opens a sound card itself, and only for the person's own click.

mod aim;
mod ask;
mod chip;
mod choices;
mod microphone;
mod notes;
mod outline;
mod panel;
mod tool;
mod words;

pub use aim::{Aimed, Target, aim};
pub use ask::{VoiceQuestion, VoiceReply, Wish};
pub use chip::{CHIP_LEAST, ChipAsk, Running, VoiceHeard, chip, chips_least};
pub use choices::{Choices, choices, how, set_choices};
pub use microphone::{Chosen, Ears, Microphone};
pub use notes::{NoteAsk, Notes, Told};
pub use outline::{Filmed, outline};
pub use tool::{ToolMenu, tool_button, tool_width};
