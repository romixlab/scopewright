//! The way to a running Scopewright for a program outside it (SCR-3).
//!
//! [connect] finds the app's window and answers with a [Client]: the command API as the app's own panels call it, over one
//! connection that stays open until either side closes it.
//!
//! ```no_run
//! # async fn example() -> Result<(), Box<dyn std::error::Error>> {
//! use sw_client::{Options, connect};
//!
//! let app = connect(&Options::new("bench test").project("motor bench")).await?;
//! println!("connected to Scopewright {}", app.app_version());
//! app.disconnected().await;
//! # Ok(())
//! # }
//! ```
//!
//! - The program is an actor of its own under its name. It asks the person as an agent does and never counts as one.
//! - In a tile of the app it is that tile's agent: the app put the tile's token in its environment, and [connect] brings it.
//! - [Window] says where each window listens, and [hello] what both sides say before the messages of the API.

#![cfg(not(target_arch = "wasm32"))]

mod client;
mod connect;
pub mod hello;
mod seen;
mod tile;
mod window;

pub use client::Client;
pub use connect::{ConnectError, Options, Versions, connect};
pub use hello::{Refusal, TileToken};
pub use seen::{Seen, seen};
pub use tile::{TILE_VARIABLE, VariableError, WINDOW_VARIABLE, addressed, value, variable};
pub use window::{WINDOWS_MAX, Window, WindowError, running, socket_dir};
