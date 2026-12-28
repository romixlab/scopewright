//! The session a timeline draws its scripts of.

use sw_commands::Commands;
use sw_panels::Api;

/// The session a timeline draws, as a frame sees it.
#[derive(Clone, Copy)]
pub struct Stage<'a> {
    /// The window's egui.
    pub ctx: &'a egui::Context,
    /// The session's commands, as the person at the window.
    pub api: Option<&'a Api>,
    /// The session.
    pub commands: &'a Commands,
}
