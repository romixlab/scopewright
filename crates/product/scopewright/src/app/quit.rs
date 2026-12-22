//! The end of the app, on every way out of the window (PLAT-8): its close button, a menu or shortcut of the system,
//! and the update's Restart.

use super::App;

impl App {
    /// Lets no agent call any more, then closes the file of every open project.
    pub(super) fn quit(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(agents) = self.agents.take() {
            agents.close();
        }
        self.session.commands().quit();
    }
}
