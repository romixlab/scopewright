//! The hosts of the app's ways in: how an agent or a program on this PC reaches a running Scopewright.
//!
//! - [McpHost]: the two sockets the app listens on, a pair per window: one of MCP, one of the command API for programs
//!   that connect with `sw_client` (SCR-3). Only its own user can open them: they lie in a folder of mode 0700, have mode
//!   0600, and the system's word on who connects is checked at each accept (on Windows, a named pipe with that user as
//!   its one access entry).
//! - [stdio]: the bridge behind `scopewright mcp`, for an agent that starts its MCP server as a program. It only
//!   copies bytes to the socket, after one line with the token of the tile the agent runs in, if it runs in one (AI-27); the
//!   app's gate, policies and approvals rule it like any connection. [own_bridge] is the same over other pipes, for a command
//!   of this program that calls the app itself (AI-49).
//! - [Outside]: where the app listens for agents of its tiles that run on another PC (AI-32), only while one does.
//!
//! Each connection is an agent actor of its own; one with the token of a tile is that tile's agent. None counts as the person.

mod api_devices;
mod api_server;
mod api_socket;
mod bridge;
mod greeting;
mod handshake;
mod host;
mod marks;
mod outside;
mod waiting;

pub use api_socket::PROGRAMS_MAX;
pub use bridge::{BridgeError, bridge, far_bridge, is_in_tile, own_bridge, stdio};
pub use host::{HostError, McpHost, SESSIONS_MAX};
pub use outside::{Net, OUTSIDE_SESSIONS_MAX, Outside};
pub use sw_client::{Seen, WINDOWS_MAX, Window, WindowError, running, seen, socket_dir};

// The edge of the crate map; the `as _` goes once code names the crate.
// TODO(AI-6): the session without a window names it.
use sw_link as _;
