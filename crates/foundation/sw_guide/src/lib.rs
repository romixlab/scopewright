//! What an agent is told of Scopewright (AI-31): a text at the start, worked calls by topic, and what the app can do,
//! by area or by the words of a job.
//!
//! - [START] and [TOPICS] are Markdown files, `guide/*.md`. `sw_mcp`'s tests run every worked call in them.
//! - [Ability] is what the app can do today, a line each, from the `agents` blocks of the files in `features/`. The
//!   table of them is written by a test of this crate, which also holds it to the files.
//! - [Guide] answers an [Ask]: the tool `guide` of `sw_mcp` and `scopewright guide` both give its text.

mod ability;
mod commands;
mod find;
mod guide;
// written by tests/it/table.rs, a line per ability
#[rustfmt::skip]
mod table;
mod topics;
mod words;

pub use ability::{AREAS, Ability, Area, WINDOW};
pub use commands::{Command, Commands};
pub use guide::{Ask, Door, FOUND_MAX, Guide, Unknown};
pub use topics::{START, TOPICS, Topic, topic};
