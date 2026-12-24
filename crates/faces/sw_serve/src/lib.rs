//! The hosts of the MCP face: how an agent on this PC reaches a running Scopewright.
//!
//! - [McpHost]: the socket the app listens on, one per window. Only its own user can open it: it lies in a folder of
//!   mode 0700, has mode 0600, and the system's word on who connects is checked at each accept (on Windows, a named
//!   pipe with that user as its one access entry).
//! - [stdio]: the bridge behind `scopewright mcp`, for an agent that starts its MCP server as a program. It only
//!   copies bytes to the socket, after one line with the token of the tile the agent runs in, if it runs in one (AI-27); the
//!   app's gate, policies and approvals rule it like any connection.
//! - [Outside]: where the app listens for agents of its tiles that run on another PC (AI-32), only while one does.
//!
//! Each connection is a session of [sw_mcp::McpFace], so an agent actor of its own.

mod bridge;
mod greeting;
mod handshake;
mod host;
mod marks;
mod outside;
mod waiting;
mod window;

pub use bridge::{BridgeError, bridge, far_bridge, stdio};
pub use host::{HostError, McpHost, SESSIONS_MAX};
pub use outside::{Net, OUTSIDE_SESSIONS_MAX, Outside};
pub use window::{WINDOWS_MAX, Window, WindowError, running, socket_dir};

// The edges of the crate map; each `as _` goes once code names the crate.
// TODO(AI-6): the session without a window names them.
use sw_commands as _;
use sw_link as _;
