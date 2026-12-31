//! What an agent is told of Scopewright (AI-31): a text at the start, and worked calls by topic.
//!
//! The texts are Markdown files, `guide/*.md`. `sw_mcp` serves them, and its tests run every worked call.

mod topics;

pub use topics::{START, TOPICS, Topic, topic};
