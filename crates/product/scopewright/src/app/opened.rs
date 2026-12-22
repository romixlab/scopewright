//! Lays out a project opened anew as it was saved (PLAT-8): its tabs in the main window, and its own OS window.

use eframe::egui;
use serde_json::Value;
use sw_api::sw_api_types::SessionId;

use super::App;
use crate::arrange::PROJECTS_MAX;
use crate::own_layout::{OwnLayout, OwnWindow};

impl App {
    /// Takes the projects opened anew since the last call. Call it before the widgets' logic: the tiles know their
    /// projects when [App::lay_out_opened] runs.
    pub(super) fn take_opened(&mut self) {
        self.opened.extend(self.arrangements.take_projects());
        let over = self.opened.len().saturating_sub(PROJECTS_MAX);
        self.opened.drain(..over);
    }

    /// Lays out each project taken by [App::take_opened]; one the main window's tabs do not list yet waits, one closed
    /// is let go.
    pub(super) fn lay_out_opened(&mut self, ctx: &egui::Context) {
        for (id, kept) in std::mem::take(&mut self.opened) {
            let commands = self.session.commands();
            let Some(info) = commands.session_info(id) else { continue };
            let layout = OwnLayout::read(&kept);
            let laid_out = if let Some(window) = self.windows.iter_mut().find(|window| window.shows(id)) {
                // The project opened in this window: it takes the whole layout, the main window none.
                let shell = layout.window.map(|window| window.shell).or(layout.tabs);
                shell.map_or(Ok(()), |shell| window.shell_mut().arrange(shell))
            } else if self.main.tabs.lists(id, |other| commands.session_info(other).is_some()) {
                self.lay_out(ctx, id, layout)
            } else {
                self.opened.push((id, kept));
                continue;
            };
            if let Err(error) = laid_out {
                self.warn(format!("{}'s own layout is not restored: {error}", &*info.name));
            }
        }
    }

    /// Adds the tabs of `layout` to the main window for session `id`, and opens its own window; the main window's last
    /// project has none, so that window's tiles go to the main window too.
    fn lay_out(&mut self, ctx: &egui::Context, id: SessionId, layout: OwnLayout) -> Result<(), ve_app::ArrangementError> {
        let OwnLayout { tabs, window } = layout;
        let mut to_main: Vec<Value> = tabs.into_iter().collect();
        if let Some(OwnWindow { rect, shell }) = window {
            if self.main.tabs.stays(id).is_none() {
                self.move_out(ctx, id, rect);
            }
            match self.windows.iter_mut().find(|window| window.session() == Some(id)) {
                Some(window) => window.shell_mut().arrange(shell)?,
                None => to_main.push(shell),
            }
        }
        self.main.add_tabs(id, to_main)
    }
}
