//! Many dongles at a glance: which there are, how each stands, and what one button did to several (DEV-35).
//!
//! [Listing] is the dongles the session lists, and those that left. [Glance] is what a tile follows of its dongle,
//! [Distant] the same at a slow pace for a tile out of view. [Standing] says in a word how a dongle is, [Batch] what
//! became of each dongle a button acted on.

mod batch;
mod console;
mod glance;
mod listing;
mod standing;

pub use batch::{Act, Batch, Outcome, Target};
pub use console::{Console, LINE_MAX};
pub use glance::{Distant, Glance};
pub use listing::{Dongle, FARM_MAX, Host, Listing, Presence};
pub use standing::{Filter, Standing};

#[cfg(test)]
mod tests;
