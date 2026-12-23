//! Where a widget opens that an agent asked for, and the widgets it asks to bring to the front (AI-28).

use sw_api::sw_api_types::SessionId;
use sw_commands::{Placement, Reveal};

use super::App;
use crate::project_window::ProjectWindow;
use crate::window::Window;

impl App {
    /// The project of the agent whose tile `placement` names.
    pub(super) fn session_of(&self, placement: Option<Placement>) -> Option<SessionId> {
        let tile = placement?.at?;
        let seats = self.session.commands().agents().seats();
        seats.into_iter().find(|seat| seat.tile == tile).map(|seat| seat.session)
    }

    /// The window that shows session `of`: one of its own, else the main one.
    pub(super) fn window_of(&mut self, of: Option<SessionId>) -> &mut Window {
        let own = self.windows.iter_mut().find(|own| of.is_some() && own.session() == of);
        own.map_or(&mut self.main, ProjectWindow::window_mut)
    }

    /// Brings each widget an agent asked for since the last frame to the front of its tile.
    pub(super) fn reveal_asked(&mut self) {
        for Reveal { widget, session } in self.session.commands().take_reveals() {
            // TODO(AI-28): the open widget named so, on whichever page or window it is, through `Shell::reveal_widget`; its
            // page and project come to the front, and never the window over another app.
            let _window = self.window_of(Some(session));
            self.warn(format!("The {} was not brought to the front", widget.kind.as_str()));
        }
    }
}
