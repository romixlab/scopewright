//! Lays out a project opened anew as it was saved (PLAT-8), in the main window or in its own OS window, and moves its
//! tiles between the two; lays out a saved layout (PLAT-9).

use eframe::egui;
use serde_json::Value;
use sw_api::sw_api_types::SessionId;

use super::App;
use crate::arrange::{self, Asked, PROJECTS_MAX};
use crate::own_layout::{OwnLayout, OwnWindow};
use crate::own_tabs::Beside;
use crate::project_window::{First, Kept, ProjectWindow};
use crate::window::Window;
use sw_panels::Opened;
use sw_scene_ui::scene;

impl App {
    /// Takes the projects opened anew since the last call.
    fn take_opened(&mut self) {
        self.opened.extend(self.arrangements.take_projects());
        let over = self.opened.len().saturating_sub(PROJECTS_MAX);
        self.opened.drain(..over);
    }

    /// Lays out each project opened anew; one that no window can take yet waits, one closed is let go. Whether one was
    /// laid out. Call it before a window brings a desk to the front: a project shows its tiles from its first frame on.
    pub(super) fn lay_out_opened(&mut self) -> bool {
        self.take_opened();
        let mut any = false;
        for (id, kept) in std::mem::take(&mut self.opened) {
            let commands = self.session.commands();
            let Some(info) = commands.session_info(id) else { continue };
            let layout = OwnLayout::read(&kept);
            if let Some(window) = self.windows.iter().find(|window| window.shows(id)) {
                // The project opened in this window, which stays where it is.
                let lay_out = laying_out(id, &info.name, parts(layout.tabs, layout.window));
                if !window.order(lay_out) {
                    self.warn(format!("{}'s own layout is not restored: its window does not answer", info.name.as_str()));
                }
            } else if self.takes(id, &layout) {
                self.lay_out(id, &info.name, layout);
            } else {
                self.opened.push((id, kept));
                continue;
            }
            any = true;
        }
        any
    }

    /// Lays out each project opened while the windows drew, and has the frame drawn again with its tiles before it shows.
    pub(super) fn lay_out_late(&mut self, ctx: &egui::Context) {
        if self.lay_out_opened() {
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

    /// Lays out session `id`, named `name`, as `layout` says: in the main window, or in the window of its own it opens. The main
    /// window's last project has none, so its tiles go to the main window.
    fn lay_out(&mut self, id: SessionId, name: &str, layout: OwnLayout) {
        let OwnLayout { tabs, window } = layout;
        if let Some(OwnWindow { rect, .. }) = &window
            && self.main.tabs.stays(id).is_none()
        {
            self.move_out(id, *rect);
        }
        self.run_in(Some(id), laying_out(id, name, parts(tabs, window)));
    }

    /// Sends the desk of session `id` to the window opened last, which is to show it. The main window's own goes once that
    /// one has it, so no program of a tile is left without one.
    pub(super) fn desk_out(&self, id: SessionId) {
        let Some(own) = self.windows.last() else { return };
        let desk = self.main.tabs_of(id).into_iter().collect();
        let link = own.linked();
        let is_sent = own.order(move |window| match window.lay_out(id, desk) {
            Ok(()) => link.lock().has_desk = true,
            Err(error) => window.warn(format!("The project's tiles did not move with it: {error}")),
        });
        if !is_sent {
            self.warn("The project's tiles did not move with it: its window does not answer".to_owned());
        }
    }

    /// Moves the project of `window`, taken out of the windows, back to a tab of the main window with its tiles; the
    /// main window focuses it.
    pub(super) fn back(&mut self, window: ProjectWindow) {
        if let Some(id) = window.session() {
            let (desk, agents) = {
                let mut link = window.link();
                (link.desk.take(), link.agents.take())
            };
            self.main.take_agents(agents);
            if let Err(error) = self.main.lay_out(id, desk.into_iter().collect()) {
                self.warn(format!("The project's tiles did not move with it: {error}"));
            }
            self.main.tabs.focus(id);
        }
        window.close();
        self.main.tabs.set_elsewhere(self.windowed());
    }

    /// Lays out the main window's project as a layout `asked` for keeps that window's tiles, and opens each project it keeps in a
    /// window of its own that no window shows.
    pub(super) fn restore(&mut self, asked: &Asked) {
        let Asked { arrangement, keeps_tiles } = asked;
        let mut kept = arrange::kept(arrangement);
        if *keeps_tiles {
            self.move_windows(&kept);
        }
        let shown: Vec<Kept> = self.windows.iter().filter_map(ProjectWindow::kept).collect();
        kept.retain(|kept| !shown.iter().any(|shown| shown.project == kept.project));
        let leaving: Vec<SessionId> = kept.iter().filter_map(|kept| self.main.tabs.session_at(&kept.project)).collect();
        let front = self.session.commands().focused();
        // the tiles are for the project the main window goes to when the one in front leaves it
        let stays = leaving.contains(&front).then(|| self.main.tabs.other_than(&leaving)).flatten();
        if let Some(shell) = arrange::shell_of(arrangement)
            && let Err(error) = self.main.lay_out_saved(stays.unwrap_or(front), shell, *keeps_tiles)
        {
            self.warn(format!("The layout's tiles could not be restored: {error}"));
        }
        for Kept { project, rect } in kept {
            let connection = match self.session.commands().window() {
                Ok(connection) => connection,
                Err(error) => return self.warn(format!("The layout's window for {project} stays closed: {error}")),
            };
            let open = self.main.tabs.session_at(&project);
            self.open_window(connection, First::Project(project), rect);
            if let Some(id) = open {
                self.desk_out(id);
            }
        }
    }

    /// Moves each open window of a project to where `kept` has it.
    fn move_windows(&self, kept: &[Kept]) {
        for window in &self.windows {
            let Some(now) = window.kept() else { continue };
            let wanted = kept.iter().find(|kept| kept.project == now.project).and_then(|kept| kept.rect);
            let Some(rect) = wanted.filter(|rect| now.rect != Some(*rect)) else {
                continue;
            };
            if !window.order(move |window| window.move_to(rect)) {
                self.warn(format!("The window of {} stays where it is: it does not answer", now.project));
            }
        }
    }

    /// Opens `opened`, a widget the layout gained, at the tile it was asked at, else on the desk of the project it shows,
    /// else of the agent that opened it, else of the one in front: a tile of the demo does not land among those of the project the person went back to
    /// meanwhile.
    pub(super) fn open_gained(&mut self, opened: Opened) {
        let Opened { named, widget, run, session, placement } = opened;
        scene::note_opened(&self.host.main, widget.as_ref(), named);
        let shown = session.or_else(|| run.and_then(|run| self.main.session_with(run)));
        let spot = placement.map(|placement| self.spot_of(placement));
        let (at, spot) = spot.map_or((None, None), |(at, spot)| (at, Some(spot)));
        // a tile named is where it is, whatever the widget shows
        let is_named = spot.is_some_and(|spot| matches!(spot.at, Some(Beside::Tile(_))));
        let of = if is_named { at } else { shown.or(at) };
        self.open_in(of, (widget, spot));
    }
}

/// Has a window lay out session `id`, named `name`, as `parts` say.
fn laying_out(id: SessionId, name: &str, parts: Vec<Value>) -> impl FnOnce(&mut Window) + Send + use<> {
    let name = name.to_owned();
    move |window| {
        if let Err(error) = window.lay_out(id, parts) {
            window.warn(format!("{name}'s own layout is not restored: {error}"));
        }
    }
}

/// The parts of a layout one window lays out: `tabs`, then those of the project's own `window`, whose active tab is
/// shown.
fn parts(tabs: Option<Value>, window: Option<OwnWindow>) -> Vec<Value> {
    tabs.into_iter().chain(window.map(|window| window.shell)).collect()
}
