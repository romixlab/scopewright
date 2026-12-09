//! The areas the session does not serve yet: each command answers `unimplemented`.
// TODO(AI-7): serve session, capture, hub, view, layouts and library through sw_commands.

mod capture;
mod hub;
mod layouts;
mod library;
mod session;
mod view;

/// An area whose commands answer `unimplemented`.
pub struct Unserved;
