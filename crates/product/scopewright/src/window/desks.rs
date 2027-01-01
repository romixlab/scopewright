//! The desks of a window (PLAT-60): what lays them out, brings them to the front and opens a tile on one.

use super::Window;
use crate::agent_tiles::{self, Lifted, Which};
use crate::own_tabs::{self, Spot};
use eframe::egui;
use sw_agent_ui::is_agent;
use sw_api::sw_api_types::{RunId, SessionId};
use sw_api::sw_layouts_api::WidgetPlace;
use sw_panels::Home;
use ve_app::prelude::Widget;

impl Window {
    /// The tabs of session `id`'s project, for the project to keep; `None` when the window has no desk of it.
    pub(crate) fn tabs_of(&self, id: SessionId) -> Option<serde_json::Value> {
        own_tabs::of(&self.shell, id)
    }

    /// Lays out the desk of session `id` as `kept`, the parts its project kept.
    ///
    /// # Errors
    ///
    /// As [`own_tabs::Desks::lay_out`].
    pub(crate) fn lay_out(&mut self, id: SessionId, kept: Vec<serde_json::Value>) -> Result<(), ve_app::ArrangementError> {
        self.desks.lay_out(&mut self.shell, id, kept)
    }

    /// Lays out the desk of session `id` as `kept`, a saved layout of the whole window, agents' tiles included. Play goes on
    /// where it is: a layout changes the tiles alone. With `keeps_tiles` each open tile that `kept` has as it is now stays the
    /// one it is.
    ///
    /// # Errors
    ///
    /// As [`own_tabs::Desks::lay_out_whole`].
    pub(crate) fn lay_out_saved(
        &mut self,
        id: SessionId,
        kept: serde_json::Value,
        keeps_tiles: bool,
    ) -> Result<(), ve_app::ArrangementError> {
        let _play = Home::of(self.shell.context()).ctx().map(|ctx| sw_timeline_ui::keep_play(&ctx));
        if keeps_tiles {
            self.desks.lay_out_kept(&mut self.shell, id, kept)
        } else {
            self.desks.lay_out_whole(&mut self.shell, id, vec![kept])
        }
    }

    /// Moves the OS window to `rect`, where the system lets an app do so.
    pub(crate) fn move_to(&self, rect: crate::project_window::Placed) {
        let Some(ctx) = Home::of(self.shell.context()).ctx() else { return };
        ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(rect.min));
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(rect.size()));
    }

    /// Closes the desk of session `id`, which another window shows now.
    pub(crate) fn close_desk(&mut self, id: SessionId) {
        let closed = self.desks.close(&mut self.shell, id);
        self.say_fresh(closed);
    }

    /// The agents' tiles of the desk in front, for another window: this one is to go.
    pub(crate) fn lift_agents(&mut self) -> Option<Lifted> {
        let owner = self.shell.owner().to_owned();
        agent_tiles::lift(&mut self.shell, &owner, Which::All).unwrap_or_else(|error| {
            self.warn(format!("The agents' tiles do not move: {error}"));
            None
        })
    }

    /// Takes in the agents' tiles `lifted` of another window; they show from the next frame on.
    pub(crate) fn take_agents(&mut self, lifted: Option<Lifted>) {
        if let Some(lifted) = lifted {
            self.desks.take_in(lifted);
        }
    }

    /// The desk in front with every tile, for a saved layout; `None` for one that cannot be read.
    pub(crate) fn desk_shown(&self) -> Option<serde_json::Value> {
        self.shell.arrangement_of(self.shell.owner(), |widget, _| !sw_timeline_ui::is_demo_xy(widget)).ok()
    }

    /// Goes on with the desk in front at the end of the last run, `was`, for the session shown first.
    pub(crate) fn resume_desk(&mut self, was: Option<&str>) {
        let resumed = self.desks.resume(&mut self.shell, was, self.commands.focused());
        self.say_fresh(resumed);
    }

    /// Brings the desk of the session the window shows to the front, and closes those of closed projects.
    pub(crate) fn show_desk(&mut self) {
        let shown = self.desks.show(&mut self.shell, &self.commands);
        self.say_fresh(shown);
    }

    /// Warns when `laid_out` failed, which leaves a fresh desk.
    fn say_fresh(&self, laid_out: Result<(), ve_app::ArrangementError>) {
        if let Err(error) = laid_out {
            self.warn(format!("The tiles open before are not restored: {error}"));
        }
    }

    /// The session whose store holds `run`: the one shown when it does; `None` when no open one does.
    pub(crate) fn session_with(&self, run: RunId) -> Option<SessionId> {
        self.commands.holding(run, None).map(|held| held.session)
    }

    /// The key of the desk the next start goes on with.
    pub(crate) fn desk_to_resume(&self) -> String {
        self.desks.to_resume(&self.shell)
    }

    /// Opens `widget` on the desk of session `of`, of the one shown when `None`: as its placement says, else as a tab in
    /// front. A demo's XY, Robot or Orientation view is a tile beside the timeline instead, which stays in
    /// front (PLAT-60, PLAT-87).
    pub(crate) fn open_widget(&mut self, of: Option<SessionId>, (widget, spot): (Box<dyn Widget>, Option<Spot>)) {
        // an agent's tile stands on the desk in front, whichever project asks for it
        let of = of.filter(|_| !is_agent(&*widget)).unwrap_or_else(|| self.commands.focused());
        let is_model = sw_poses_ui::is_robot(&*widget) || sw_orient_ui::is_orientation(&*widget);
        let beside = self.commands.is_demo(of) && (is_model || sw_timeline_ui::is_xy(&*widget));
        let default = if beside { WidgetPlace::Beside } else { WidgetPlace::Tab };
        self.desks.open_on(&mut self.shell, of, (widget, spot.unwrap_or(Spot::of(default))));
    }
}
