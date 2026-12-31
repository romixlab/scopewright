//! A window's Inspector (PLAT-2): the details of what was picked last in the window, in the right panel, and what opens it.

use eframe::egui;
use sw_panels::inspected::{self, Details};
use ve_app::ve_shell::RIGHT_PANEL;
use ve_basics::actions::Source;
use ve_theme::panel::Shown;

use super::Window;

/// Draws the Inspector: `details`, or what it is for while nothing is picked.
pub(super) fn ui(ui: &mut egui::Ui, details: Option<&Details>) {
    match details {
        Some(details) => inspected::show(ui, details),
        None => sw_inspector_ui::inspector(ui),
    }
}

impl Window {
    /// Follows what the widgets drawn in this frame offer the Inspector, and opens the right panel where an act needs it.
    pub(super) fn settle_inspector(&mut self, ctx: &egui::Context) {
        let shown = self.shell.chrome().right_panel_state().shown;
        if !inspected::settle(ctx, shown == Shown::Open) {
            return;
        }
        // the shell's action goes from open to the rail, to hidden, to open
        let steps = if shown == Shown::Rail { 2 } else { 1 };
        for _step in 0..steps {
            if let Err(refused) = self.shell.actions_mut().trigger(RIGHT_PANEL, Source::Code) {
                self.warn(refused.to_string());
            }
        }
        ctx.request_repaint();
    }
}
