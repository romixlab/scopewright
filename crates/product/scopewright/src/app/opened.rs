//! Lays out a project opened anew as it was saved (PLAT-8), in the main window or in its own OS window, and moves its
//! tiles between the two; lays out a saved layout (PLAT-9).

use eframe::egui;
use serde_json::Value;
use sw_api::sw_api_types::SessionId;

use super::App;
use crate::arrange::{self, PROJECTS_MAX};
use crate::own_layout::{OwnLayout, OwnWindow};
use crate::project_window::{First, Kept, ProjectWindow};
use sw_panels::Opened;

impl App {
    /// Takes the projects opened anew since the last call.
    fn take_opened(&mut self) {
        self.opened.extend(self.arrangements.take_projects());
        let over = self.opened.len().saturating_sub(PROJECTS_MAX);
        self.opened.drain(..over);
    }

    /// Lays out each project opened anew; one that no window can take yet waits, one closed is let go. Whether one was
    /// laid out. Call it before a window brings a desk to the front: a project shows its tiles from its first frame on.
    pub(super) fn lay_out_opened(&mut self, ctx: &egui::Context) -> bool {
        self.take_opened();
        let mut any = false;
        for (id, kept) in std::mem::take(&mut self.opened) {
            let commands = self.session.commands();
            let Some(info) = commands.session_info(id) else { continue };
            let layout = OwnLayout::read(&kept);
            let laid_out = if let Some(window) = self.windows.iter_mut().find(|window| window.shows(id)) {
                // The project opened in this window, which stays where it is.
                window.window_mut().lay_out(id, parts(layout.tabs, layout.window))
            } else if self.takes(id, &layout) {
                self.lay_out(ctx, id, layout)
            } else {
                self.opened.push((id, kept));
                continue;
            };
            any = true;
            if let Err(error) = laid_out {
                self.warn(format!("{}'s own layout is not restored: {error}", &*info.name));
            }
        }
        any
    }

    /// Lays out each project opened while the windows drew, and has the frame drawn again with its tiles before it shows.
    pub(super) fn lay_out_late(&mut self, ctx: &egui::Context) {
        if self.lay_out_opened(ctx) {
            ctx.request_discard("a project's tiles are laid out");
            // Where egui draws no more passes the next frame has them.
            ctx.request_repaint();
        }
    }

    /// Whether the main window can take the project of session `id`, which kept `layout`: once it shows the project,
    /// or its tabs list it. A project of a window of its own waits for both the tabs and the end of its opening: until
    /// then the main window counts the empty project it takes the place of, and would be left with no other.
    fn takes(&self, id: SessionId, layout: &OwnLayout) -> bool {
        let commands = self.session.commands();
        let shown = layout.window.is_none() && commands.focused() == id;
        shown || (!commands.opens(id) && self.main.tabs.lists(id, |other| commands.session_info(other).is_some()))
    }

    /// Lays out session `id` as `layout` says: in the main window, or in the window of its own it opens. The main
    /// window's last project has none, so its tiles go to the main window.
    fn lay_out(&mut self, ctx: &egui::Context, id: SessionId, layout: OwnLayout) -> Result<(), ve_app::ArrangementError> {
        let OwnLayout { tabs, window } = layout;
        if let Some(OwnWindow { rect, .. }) = &window
            && self.main.tabs.stays(id).is_none()
        {
            self.move_out(ctx, id, *rect);
        }
        let own = self.windows.iter_mut().find(|own| own.session() == Some(id));
        let shows = own.map_or(&mut self.main, ProjectWindow::window_mut);
        shows.lay_out(id, parts(tabs, window))
    }

    /// Moves the desk of session `id` from the main window to the window opened last, which is to show it.
    pub(super) fn desk_out(&mut self, id: SessionId) {
        let Some(own) = self.windows.last_mut() else { return };
        let desk = self.main.take_desk(id);
        if let Err(error) = own.window_mut().lay_out(id, desk.into_iter().collect()) {
            self.warn(format!("The project's tiles did not move with it: {error}"));
        }
    }

    /// Moves the project of `window`, taken out of the windows, back to a tab of the main window with its tiles; the
    /// main window focuses it.
    pub(super) fn back(&mut self, mut window: ProjectWindow) {
        if let Some(id) = window.session() {
            let desk = window.window_mut().take_desk(id);
            if let Err(error) = self.main.lay_out(id, desk.into_iter().collect()) {
                self.warn(format!("The project's tiles did not move with it: {error}"));
            }
            self.main.tabs.focus(id);
        }
        self.main.tabs.set_elsewhere(self.windowed());
    }

    /// Lays out the main window's project as a layout's `arrangement` keeps that window's tiles, and opens each project
    /// it keeps in a window of its own that no window shows.
    pub(super) fn restore(&mut self, ctx: &egui::Context, arrangement: &Value) {
        let mut kept = arrange::kept(arrangement);
        kept.retain(|kept| !self.windows.iter().any(|window| window.path() == Some(kept.project.as_str())));
        let leaving: Vec<SessionId> = kept.iter().filter_map(|kept| self.main.tabs.session_at(&kept.project)).collect();
        let front = self.session.commands().focused();
        // the tiles are for the project the main window goes to when the one in front leaves it
        let stays = leaving.contains(&front).then(|| self.main.tabs.other_than(&leaving)).flatten();
        if let Some(shell) = arrange::shell_of(arrangement)
            && let Err(error) = self.main.lay_out(stays.unwrap_or(front), vec![shell])
        {
            self.warn(format!("The layout's tiles could not be restored: {error}"));
        }
        for Kept { project, rect } in kept {
            let connection = match self.session.commands().window() {
                Ok(connection) => connection,
                Err(error) => return self.warn(format!("The layout's window for {project} stays closed: {error}")),
            };
            let open = self.main.tabs.session_at(&project);
            self.open_window(ctx, connection, First::Project(project), rect);
            if let Some(id) = open {
                self.desk_out(id);
            }
        }
    }

    /// Opens `opened`, a widget the layout gained, on the desk of the project it shows, else of the agent that opened it,
    /// else of the one in front: a tile of the demo does not land among those of the project the person went back to
    /// meanwhile.
    pub(super) fn open_gained(&mut self, opened: Opened) {
        let Opened { widget, run, placement } = opened;
        let shown = run.and_then(|run| self.main.session_with(run));
        let of = shown.or_else(|| self.session_of(placement));
        self.window_of(of).open_widget(of, (widget, placement));
    }
}

/// The parts of a layout one window lays out: `tabs`, then those of the project's own `window`, whose active tab is
/// shown.
fn parts(tabs: Option<Value>, window: Option<OwnWindow>) -> Vec<Value> {
    tabs.into_iter().chain(window.map(|window| window.shell)).collect()
}
