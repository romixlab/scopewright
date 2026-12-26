//! The way to a running Scopewright for a program outside it (SCR-3): finds the app, starts one without a window, and
//! says which tile the program runs in.

mod window;

pub use window::{WINDOWS_MAX, Window, WindowError, running, socket_dir};

// TODO(SCR-3): `connect()`, which answers the command API as `sw_api::ScopewrightDyn`

// The edge of the crate map; the `as _` goes once code names the crate.
use sw_api as _;
