//! The projects in OS windows of their own (PLAT-8): each runs by itself ([`crate::project_app`]). The app opens them, does
//! what they ask, and has them do what concerns their project.

use sw_api::sw_api_types::SessionId;

use super::App;
use super::placing::{Hunt, Of};
use crate::project_window::{First, Placed, ProjectWindow};
use crate::window::{Asked, Window};

impl App {
    /// The sessions shown in OS windows of their own, oldest window first.
    pub fn windowed(&self) -> Vec<SessionId> {
        self.windows.iter().filter_map(ProjectWindow::session).collect()
    }

    /// The window of its own that shows session `id`.
    pub(super) fn own_window(&self, id: SessionId) -> Option<&ProjectWindow> {
        self.windows.iter().find(|window| window.session() == Some(id))
    }

    /// Moves session `id`, a tab of the main window, to an OS window of its own at `at`: the main window focuses
    /// another tab when it showed it. The main window's last tab stays, with a warning.
    pub fn move_out(&mut self, id: SessionId, at: Option<Placed>) {
        if let Some(reason) = self.main.tabs.stays(id) {
            return self.warn(format!("The project stays: {reason}"));
        }
        let connection = match self.session.commands().window() {
            Ok(connection) => connection,
            Err(error) => return self.warn(format!("The project stays: {error}")),
        };
        if self.main.tabs.current() == Some(id) && !self.main.tabs.pick_other(id) {
            return self.warn(format!("The project stays: {}", sw_session_ui::KEEPS_ONE));
        }
        self.open_window(connection, First::Session(id), at);
        self.desk_out(id);
    }

    /// A project window over `connection` showing `first`, at `at`.
    pub(super) fn open_window(&mut self, connection: sw_commands::Window, first: First, at: Option<Placed>) {
        let (name, path) = match &first {
            First::Session(id) => (self.main.tabs.name_of(*id).map(str::to_owned), self.main.tabs.path_of(*id).map(str::to_owned)),
            First::Project(path) => (None, Some(path.clone())),
        };
        let window = ProjectWindow::open(&self.host, connection, first, self.dialogs.clone(), (at, name.as_deref()));
        window.link().told.path = path;
        self.windows.push(window);
        self.main.tabs.set_elsewhere(self.windowed());
    }

    /// Moves session `id`, shown in an OS window of its own, back to a tab of the main window, which focuses it: in one of
    /// the next frames, as its window sends the tiles.
    pub fn move_back(&mut self, id: SessionId) {
        if let Some(window) = self.own_window(id) {
            window.send_back();
        }
    }

    /// Does `order` in the window that shows session `of`: in one of its own in its next frame, else in the main one now.
    pub(super) fn run_in(&mut self, of: Option<SessionId>, order: impl FnOnce(&mut Window) + Send + 'static) {
        let Some(own) = of.and_then(|id| self.own_window(id)) else {
            return order(&mut self.main);
        };
        if !own.order(order) {
            self.warn("A project's window does not answer: what was asked of it is left out".to_owned());
        }
    }

    /// Does what a window asked of the app.
    pub(super) fn follow_asked(&mut self, asked: Vec<Asked>) {
        for asked in asked {
            match asked {
                Asked::MoveOut(id) => self.move_out(id, None),
                Asked::Raise(id) => {
                    if let Some(window) = self.own_window(id) {
                        window.raise();
                    }
                }
                Asked::Shown(id) => self.shown_elsewhere(id),
                Asked::Close(id) => self.close_project(id),
                Asked::Clear(call) => self.asked.clear(call),
                Asked::GoOn(id, asked) => self.hunt(Hunt::new(id, Of::GoOn(asked), self.places_from(id))),
                Asked::Terminal(id, ask) => self.hunt(Hunt::new(id, Of::Terminal(ask), self.places_from(id))),
                // [Self::follow_windows] does it, which has the window
                Asked::Back => {}
            }
        }
    }

    /// Leaves the project `id` to the window that shows it now.
    fn shown_elsewhere(&mut self, id: SessionId) {
        if self.main.tabs.current() == Some(id) {
            self.main.tabs.pick_other(id);
        }
        self.main.tabs.set_elsewhere(self.windowed());
    }

    /// Takes what the project windows told and asked since the last frame. One whose project closed, or that the person
    /// sent back, goes.
    pub(super) fn follow_windows(&mut self, ctx: &eframe::egui::Context) {
        for window in &mut self.windows {
            window.follow(ctx);
        }
        let mut hunts = Vec::new();
        let mut index = 0;
        while let Some(window) = self.windows.get(index) {
            let news = window.take_news();
            hunts.extend(news.hunts);
            if let Some(id) = window.session().filter(|_| news.has_desk) {
                // the window shows the project's tiles: those left here would be twice
                self.main.close_desk(id);
            }
            if news.ended {
                self.main.tell(news.early);
                self.main.take_agents(window.link().agents.take());
                self.windows.remove(index).close();
                self.main.tabs.set_elsewhere(self.windowed());
                continue;
            }
            if news.asked.contains(&Asked::Back) || window.is_lost() {
                let window = self.windows.remove(index);
                self.back(window);
                continue;
            }
            self.follow_asked(news.asked);
            index += 1;
        }
        for hunt in hunts {
            self.hunt(hunt);
        }
    }
}
