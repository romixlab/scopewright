//! The updates of the app (PLAT-48): the badge of the main window and the `updates` commands, over one source.

use eframe::egui;
use std::sync::Arc;

use super::App;

impl App {
    /// Shows the updates over `source` in the top bar's badge, Restart planning into `relaunch`, and answers the `updates` commands
    /// from it (PLAT-48); a restart closes `ctx`'s window.
    pub fn use_updates(&mut self, ctx: &egui::Context, source: Arc<dyn crate::updates::UpdateSource>, relaunch: ve_update::Relaunch) {
        let commands = self.session.commands().clone();
        self.show_updates(ctx, crate::updates::Updates::new(source, self.layered.settings().updates, relaunch, commands));
    }

    /// Shows `updates` in the top bar's badge and answers the `updates` commands from its source (PLAT-48); a restart
    /// closes `ctx`'s window.
    pub fn show_updates(&mut self, ctx: &egui::Context, updates: crate::updates::Updates) {
        self.session.commands().use_updater(updates.updater(ctx));
        self.main.updates = Some(updates);
    }
}
