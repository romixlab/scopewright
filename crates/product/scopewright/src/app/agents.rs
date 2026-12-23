//! What the app tells the agents' tiles, and the programs' end with it (AI-25, AI-27).

use super::App;

impl App {
    /// Tells the tiles which window their agents connect to. Call it whenever the agents' socket opens or closes.
    pub(super) fn tell_tiles(&self) {
        let window = self.agents.as_ref().map(|host| host.window().number());
        self.session.commands().agents().set_window(window);
    }

    /// Asks every agent's program to end, with the app; wait for them once the projects are closed.
    pub(super) fn end_programs(&self) -> sw_agent::Ends {
        self.session.commands().agents().end_all()
    }
}
