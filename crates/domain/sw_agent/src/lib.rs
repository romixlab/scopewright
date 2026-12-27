//! Agents that run in a tile of the app (AI-25): which programs, how each one starts, the token that ties one to its
//! tile, and its life.
//!
//! A program belongs to the process's [Agents], not to its tile: it goes on while the tile moves to another window, and
//! ends once no tile shows it. A program started from a tile finds the app's window and its own tile in two environment
//! variables, [WINDOW_VARIABLE] and [TILE_VARIABLE]; `scopewright mcp`, which the agent starts, hands the second to the
//! app, and the connection becomes that tile's.
//!
//! Nothing here changes what an agent trusts, its sandbox or its permissions.

#[cfg(any(unix, windows))]
mod alone;
mod ask;
mod command;
mod far_look;
mod find;
mod kept;
mod life;
mod presets;
mod proof;
mod remote;
mod remote_bridge;
mod remote_end;
mod shell_env;
mod token;

pub use ask::{LINE_MAX, line_of};
pub use command::{Command, Conversation, Launch, SplitError, command, connect_gemini, split};
#[cfg(any(unix, windows))]
pub use far_look::look_there;
pub use far_look::{FarPrograms, LOOK_WAIT_MAX, LookError};
pub use find::{NotFound, expanded, find, find_in};
pub use kept::{FOLDERS_MAX, HERE_MAX, Here, KeptError, KeptHere, KeptTile, ProjectFolder};
#[cfg(not(target_arch = "wasm32"))]
pub use life::Ends;
pub use life::door::{Door, DoorError, Opened};
pub use life::link::{HoldError, Link, TILE_SESSIONS_MAX};
pub use life::run::AgentRun;
pub use life::{AGENTS_MAX, Agents, Calling, Calls, Host, Phase, Program, Shown, SitError, TellError, Working};
pub use presets::{Preset, is_instructions};
pub use proof::{End, Nonces, PROOF_TEXT_LEN, PROOF_WORD};
pub use remote::{
    ADDRESS_VARIABLE, CONFIG_VARIABLE, HOSTS_MAX, Handover, MCP_VARIABLE, REMOTES_MAX, RUN_VARIABLE, Remote, RemoteError, Trip, hosts,
    remote_command, short_host,
};
pub use shell_env::{ENV_WAIT_MAX, ShellEnv, ShellEnvError, parse as parse_env};
pub use token::{Held, OtherPc, Seat, TOKEN_TEXT_LEN, TileId, Token};

/// The environment variable with the number of the app's window, which `scopewright mcp` connects to.
pub const WINDOW_VARIABLE: &str = "SCOPEWRIGHT_WINDOW";

/// The environment variable with the tile's token. Never an argument: the arguments of a program are seen by everyone.
pub const TILE_VARIABLE: &str = "SCOPEWRIGHT_TILE";
