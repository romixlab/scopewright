//! A sound card's input as the Record panel sees it (DEV-20), with no UI: what the card says and reads over
//! eventfull's `AudioInputApi`, what the panel asks of it.
//!
//! Every value comes from the card's API through the session's commands, so the panel shows and does what an agent or
//! a remote worker can: [read] reaches the card of a role and reads its probe, state, notices, settings and
//! readings; [act] sets its format, period, setup, gain and mute, probes it again, and records or stops through the
//! session's `capture` commands. [words] puts values into the panel's words, [take] says
//! what a toast tells of a take, [watch] follows the takes of every card.

pub mod act;
pub mod place;
pub mod read;
pub mod take;
pub mod watch;
pub mod words;

pub use act::{Act, Acted};
pub use read::{Card, Reach, Readings};
