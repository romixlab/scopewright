//! The updates of the app (PLAT-48): the badge of the main window and the `updates` commands, over one source.

use eframe::egui;
use std::sync::Arc;

use super::App;

impl App {
    /// Shows the updates over `source` in the top bar's badge, Restart planning into `relaunch`, and answers the `updates` commands
    /// from it (PLAT-48); a restart closes `ctx`'s window.
    pub fn use_updates(&mut self, ctx: &egui::Context, source: Arc<dyn crate::updates::UpdateSource>, relaunch: ve_update::Relaunch) {
        let commands = self.session.commands().clone();
        let given = crate::updates::UpdatesRead::of(&self.host.settings.layered());
        self.show_updates(ctx, crate::updates::Updates::new(source, given, relaunch, commands));
    }

    /// Shows beside the badge how the last run ended, where the launcher noted a crash nobody saw yet; the person can start
    /// a bug report from it (PLAT-80).
    ///
    /// # Errors
    ///
    /// When the launcher's notes cannot be read.
    pub fn take_crash(&mut self, ctx: &egui::Context, launched: &ve_launch::Launched) -> Result<(), ve_launch::StateError> {
        let install = ve_launch::Install::new(&launched.root, sw_launch::LAUNCHER.program);
        if let Some(notice) = ve_update::CrashNotice::take(&install, crate::names::DISPLAY_NAME)? {
            self.show_crash(ctx, notice);
        }
        Ok(())
    }

    /// Shows the crash `notice` beside the badge.
    pub fn show_crash(&mut self, ctx: &egui::Context, notice: ve_update::CrashNotice) {
        if let Some(updates) = &mut self.main.updates {
            updates.crashed(ctx, notice);
        }
    }

    /// Shows `updates` in the top bar's badge and answers the `updates` commands from its source (PLAT-48); a restart
    /// closes `ctx`'s window.
    pub fn show_updates(&mut self, ctx: &egui::Context, updates: crate::updates::Updates) {
        self.session.commands().use_updater(updates.updater(ctx));
        self.main.updates = Some(updates);
    }
}
