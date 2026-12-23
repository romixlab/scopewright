//! The way to a running Scopewright for a program outside it (SCR-3): finds the app, starts one without a window, and
//! says which tile the program runs in.
//!
//! A shell: the app has no socket for the command API yet.
// TODO(SCR-3): `connect()`, which answers the command API as `sw_api::ScopewrightDyn`

// The edge of the crate map; the `as _` goes once code names the crate.
use sw_api as _;
