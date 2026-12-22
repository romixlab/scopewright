//! Removes the widgets that asked for it: their tiles in every window, and what the layout holds of them (PLAT-9).

use eframe::egui;

use super::App;
use crate::project_window::ProjectWindow;

impl App {
    /// Closes the tile of each widget that asked to be removed in this frame, and takes it out of the layout.
    pub(super) fn close_asked(&mut self, ctx: &egui::Context) {
        let asked = sw_panels::take_closing(ctx);
        if asked.is_empty() {
            return;
        }
        let shells = self.windows.iter_mut().map(ProjectWindow::shell_mut);
        for shell in core::iter::once(&mut self.main.shell).chain(shells) {
            shell.retain(|widget, _| !asked.iter().any(|closing| closing.is(widget)));
        }
        for closing in asked {
            if let Err(full) = self.opener.close(closing) {
                self.warn(format!("The layout still holds a widget removed: {full}"));
            }
        }
    }
}
