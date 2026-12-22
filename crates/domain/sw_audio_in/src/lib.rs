//! A sound card's input as the audio input panel sees it (DEV-20), with no UI: what the card says and reads over
//! eventfull's `AudioInputApi`, what the panel asks of it, and the phase the panel draws.
//!
//! Every value comes from the card's API through the session's commands, so the panel shows and does what an agent or
//! a remote worker can: [read] reaches the card of a role and reads its probe, state, notices, settings and
//! readings; [act] sets its format, period, setup, gain and mute, probes it again, and records or stops through the
//! session's `capture` commands. [Phase] says which of the panel's seven states holds; [words] puts values into the
//! panel's words, [live] follows the levels while a meter shows them, [meter] moves its bars, [take] the take: its
//! size, its marks and what a toast says of one.

pub mod act;
pub mod live;
pub mod meter;
pub mod phase;
pub mod place;
pub mod read;
pub mod take;
pub mod watch;
pub mod words;

pub use act::{Act, Acted};
pub use phase::Phase;
pub use read::{Card, Reach, Readings};
