//! The links the window opens (PLAT-86).

use super::{Asked, Window};
use crate::sharing;
use eframe::egui;
use sw_session_ui::PickKind;

impl Window {
    /// Draws the window of the link on its way and follows what the person did there; what the app is to do for it.
    pub(super) fn follow_links(&mut self, ctx: &egui::Context) -> Option<Asked> {
        let blocked = self.files.blocked(PickKind::Project);
        if self.links.ui(ctx, blocked) {
            self.files.ask_project();
        }
        if let Some(link) = self.links.take_shared() {
            self.sharing.panel.ask_to_join(&link);
            sharing::open(ctx, &mut self.shell);
        }
        self.sharing.panel.dialog_ui(ctx);
        for file in self.links.take_fetched() {
            self.files.open(file, None);
        }
        self.links.take_raise().map(Asked::Raise)
    }
}
