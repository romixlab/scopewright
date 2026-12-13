//! Typed app settings, saved and loaded so that old files keep loading.
//!
//! Today they are the defaults: the app builds [Settings::default] and hands each part to the crate it configures.
// TODO(PLAT-18): load them from files and the environment in layers.

mod mcp;

pub use mcp::{McpSettings, ReplySize};

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_paths as _;

/// Every setting of the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Settings {
    /// How agents reach the app over MCP.
    pub mcp: McpSettings,
}
