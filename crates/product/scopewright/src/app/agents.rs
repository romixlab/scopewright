//! What the app tells the agents' tiles, and the programs' end with it (AI-25, AI-27).

use sw_agent::Working;
use sw_api::sw_api_types::SessionId;

use super::App;

impl App {
    /// Tells the tiles which window their agents connect to. Call it whenever the agents' socket opens or closes.
    pub(super) fn tell_tiles(&self) {
        let window = self.agents.as_ref().map(|host| host.window().number());
        self.session.commands().agents().set_window(window);
    }

    /// The agents that work or wait in the project of `session`, or in every one: what closes asks once about them all.
    // TODO(AI-25): asked for a tile in `close_asked`, for a project and a window where they close, and in
    // `ask_before_quit` as its last question; `sw_agent_ui::EndQuestion` asks.
    #[expect(dead_code, reason = "the question of AI-25 calls it")]
    pub(super) fn working_agents(&self, session: Option<SessionId>) -> Vec<Working> {
        self.session.commands().agents().working(session)
    }

    /// Ends every agent's program, with the app.
    pub(super) fn end_programs(&self) {
        let agents = self.session.commands().agents();
        for seat in agents.seats() {
            agents.end(seat.tile);
        }
    }
}
