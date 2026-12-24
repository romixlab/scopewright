//! The one seam between the tile and the view an agent talks in.

use egui::{Context, Ui};
use ve_terminal::{LinkUse, Links, Report};

/// How a program ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Outcome {
    /// It ended by itself with exit code 0.
    pub(crate) is_good: bool,
    /// How, in words: "ended with exit code 1".
    pub(crate) text: String,
}

/// The view of a running program, which fills the tile under the strip.
pub(crate) trait Area: Send {
    /// Draws it in the rest of `ui`, its links named by `links`; the link under the pointer.
    fn ui(&mut self, ui: &mut Ui, links: &dyn Links) -> Option<LinkUse>;

    /// It is drawn in the window of `ctx` from now on.
    fn moved(&mut self, ctx: &Context);

    /// Tells the program that the keyboard is gone. Call it for each frame that does not draw the tile.
    fn hidden(&mut self);

    /// Gives it the keyboard.
    fn focus(&self, ctx: &Context);

    /// What the program said of itself since the last call: its title, its status, a bell, a text for the clipboard.
    fn take_reports(&mut self) -> Vec<Report>;

    /// How the program ended; `None` while it runs.
    fn outcome(&self) -> Option<Outcome>;
}
