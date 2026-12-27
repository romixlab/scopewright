//! What the app does in its windows for the areas the person draws around (PLAT-79): it opens the tile of an agent, brings
//! one to the front, and opens the composer of a comment in the window of its drawing.

use eframe::egui;
use im_promise::Wake;
use sw_agent::TileId;
use sw_agent_ui::AgentWidget;
use sw_api::sw_api_types::SessionId;
use sw_commands::Commands;
use ve_app::prelude::Widget;

use super::App;
use super::placing::{Hunt, Of};
use crate::areas::{Act, Around, Commented, write_comment};
use sw_scene_ui::note_tiles as tiles;

impl App {
    /// Follows the areas, before the frame draws.
    pub(super) fn follow_areas(&mut self, ctx: &egui::Context) {
        for (session, note) in tiles::take_fronts(ctx) {
            self.hunt(Hunt::new(session, Of::Noted(note), self.places_from(session)));
        }
        let around = Around {
            ctx,
            commands: self.session.commands(),
            pictures: &self.pictures,
            calls: &self.host.calls,
        };
        for act in self.areas.follow(&around) {
            match act {
                Act::OpenAgent(session, tile) => self.open_agent(session, tile),
                Act::Front(session, tile) => self.hunt(Hunt::new(session, Of::Agent(tile), self.places_from(session))),
                Act::Comment(comment) => self.compose(ctx, comment),
            }
        }
    }

    /// Opens the tile of the number `tile` in the project `session`: the person starts an agent there.
    fn open_agent(&mut self, session: SessionId, tile: TileId) {
        let tile: Box<dyn Widget> = Box::new(AgentWidget::of(tile));
        self.open_in(Some(session), (tile, None));
    }

    /// Opens the composer of `comment`, which calls as the window that shows its project.
    fn compose(&self, ctx: &egui::Context, comment: Commented) {
        let Commented { window, session, area, drawing } = comment;
        let commands = self.commands_of(session).clone();
        let across = self.host.across.clone();
        let calls = self.host.calls.with_wake(Wake::from_fn(move || across.wake_window(window)));
        let api = commands.caller().promises(calls);
        write_comment(ctx, (window, session), (area, drawing), (commands, api));
    }

    /// The commands of the window that shows the project `session`.
    fn commands_of(&self, session: SessionId) -> &Commands {
        self.own_window(session).map_or(self.session.commands(), |own| own.commands())
    }
}
