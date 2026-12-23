//! What the app tells the agents' tiles, and the programs' end with it (AI-25, AI-27).

use super::App;
use sw_settings::McpSettings;

impl App {
    /// Tells the tiles which window their agents connect to and whether a new conversation greets. Call it whenever the
    /// agents' socket opens or closes, and when the settings change.
    pub(super) fn tell_tiles(&self) {
        let window = self.agents.as_ref().map(|host| host.window().number());
        let agents = self.session.commands().agents();
        agents.set_window(window);
        agents.set_greets(self.agents_on.as_ref().is_some_and(|(_, settings)| settings.greet));
    }

    /// Follows a change of the agents' settings, once agents were taken. The socket opens again only for one it serves with:
    /// the agents connected to it would lose it.
    pub(super) fn follow_agents(&mut self) {
        let settings = self.layered.settings().mcp;
        let Some((dir, running)) = &mut self.agents_on else { return };
        if *running == settings {
            return;
        }
        let is_served_alike = McpSettings { greet: settings.greet, ..*running } == settings;
        *running = settings;
        if is_served_alike {
            return self.tell_tiles();
        }
        let dir = dir.clone();
        self.take_agents(settings, Ok(dir));
    }

    /// Asks every agent's program to end, with the app; wait for them once the projects are closed.
    pub(super) fn end_programs(&self) -> sw_agent::Ends {
        self.session.commands().agents().end_all()
    }
}
