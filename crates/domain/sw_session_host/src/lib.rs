//! The process side of the open sessions: which are open and bound to whom, which records each stream, how fast each
//! store fills.
//!
//! [sessions::Sessions] keeps the sessions open in the process and the session each connection acts on;
//! [recorders::Recorders] says which session records each device stream; [fill::Fill] forecasts when a session's
//! store in RAM reaches its limit. `sw_commands` builds each area of the command API on these.

pub mod fill;
pub mod recorders;
pub mod sessions;
