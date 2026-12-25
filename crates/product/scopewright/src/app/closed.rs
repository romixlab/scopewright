//! What closes at the end of a frame: the widgets that asked for it, their tiles in every window and what the layout
//! holds of them (PLAT-9), and the project of a tab. One question comes first while agents work there (AI-25): "Keep
//! open" closes nothing.
//!
//! Whatever else takes the tile of a working agent away, such as a layout's load or Reset layout, asks as well: the
//! agent's tile opens again first ([App::bring_back]).

use eframe::egui::{Context, ViewportCommand, ViewportId};
use std::sync::Arc;
use sw_agent::{KeptTile, Seat, TileId, Working};
use sw_agent_ui::{AgentWidget, EndAnswer, EndQuestion, tile_of};
use sw_api::sw_api_types::SessionId;
use sw_api::sw_layouts_api::WidgetPlace;
use sw_panels::Closing;
use ve_app::prelude::Widget;

use super::App;
use crate::own_tabs::{Beside, Spot};
use crate::scene;
use crate::window::Window;

/// A close that waits for the person's answer about the agents that would end with it.
pub(super) struct Ending {
    question: EndQuestion,
    what: Closes,
}

/// What closes after the answer.
enum Closes {
    /// These tiles of agents.
    Tiles {
        /// The tiles.
        tiles: Vec<TileId>,
        /// What those that asked for it are in the layout.
        closings: Vec<Closing>,
    },
    /// The project of the session.
    Project(SessionId),
}

impl Closes {
    /// It in the question.
    const fn name(&self) -> &'static str {
        match self {
            Self::Tiles { .. } => "the tile",
            Self::Project(_) => "the project",
        }
    }
}

/// Tells the widgets whose tiles close, on the thread of the window that holds them.
type Goes = Arc<dyn Fn(&dyn Widget) -> bool + Send + Sync>;

/// The tile of the agent of `seat`, as its project keeps it; opened, it shows the agent's program.
fn tile_for(seat: &Seat) -> Result<Box<dyn Widget>, serde_json::Error> {
    let kept = KeptTile {
        tile: Some(seat.tile),
        preset: Some(seat.preset),
        name: seat.name.clone(),
    };
    let tile: AgentWidget = serde_json::from_value(serde_json::to_value(kept)?)?;
    Ok(Box::new(tile))
}

impl App {
    /// Closes the tile of each widget that asked to be removed in this frame, and takes it out of the layout; asks first
    /// about an agent that works there. Call it once per frame, after the windows and all that lays out tiles: it draws the
    /// open question, and an agent without a tile by then has lost it.
    pub(super) fn close_asked(&mut self, ctx: &Context) {
        let asked = sw_panels::take_closing(ctx);
        self.close_by_command(ctx);
        if !asked.is_empty() {
            let working = self.working_agents(None);
            let (mut free, mut held) = (Vec::new(), Vec::new());
            for closing in asked {
                // the widget may be in a window that runs by itself: what is saved of it names the agent
                let tile = closing.copy().as_deref().and_then(tile_of);
                match tile.filter(|tile| working.iter().any(|agent| agent.seat.tile == *tile)) {
                    Some(tile) => held.push((tile, closing)),
                    None => free.push(closing),
                }
            }
            if !free.is_empty() {
                let goes = free.clone();
                self.close_tiles(Arc::new(move |widget| goes.iter().any(|closing| closing.is(widget))));
                self.forget(free);
            }
            let of_held = working.into_iter().filter(|agent| held.iter().any(|(tile, _)| agent.seat.tile == *tile));
            if let Some(question) = EndQuestion::new(of_held.collect()) {
                let (tiles, closings) = held.into_iter().unzip();
                self.ask_first(ctx, Ending { question, what: Closes::Tiles { tiles, closings } });
            }
        }
        self.bring_back(ctx);
        self.follow_ending(ctx);
    }

    /// Closes the tiles of the widgets that `layouts.close_widget` took out of the layout since the last frame, first asking
    /// about an agent that works in one.
    fn close_by_command(&mut self, ctx: &Context) {
        let closed = self.session.commands().take_closed();
        let shown: Vec<_> = closed.iter().filter_map(|widget| scene::showing(ctx, widget)).collect();
        if shown.is_empty() {
            return;
        }
        let working = self.working_agents(None);
        let is_held = |agent: Option<TileId>| agent.is_some_and(|tile| working.iter().any(|working| working.seat.tile == tile));
        let (held, free): (Vec<_>, Vec<_>) = shown.into_iter().partition(|(_, agent)| is_held(*agent));
        if !free.is_empty() {
            self.close_tiles(Arc::new(move |widget| free.iter().any(|(at, _)| *at == sw_panels::tile::held(widget))));
            ctx.request_repaint(); // this frame drew them
        }
        let tiles: Vec<TileId> = held.into_iter().filter_map(|(_, agent)| agent).collect();
        let of_held = working.into_iter().filter(|agent| tiles.contains(&agent.seat.tile));
        if let Some(question) = EndQuestion::new(of_held.collect()) {
            self.ask_first(ctx, Ending { question, what: Closes::Tiles { tiles, closings: Vec::new() } });
        }
    }

    /// Opens the tile of each agent that works and lost it again, beside the others of its project, and asks whether the
    /// agents shall end. The tile that opens keeps the program from its end.
    fn bring_back(&mut self, ctx: &Context) {
        let lost = self.session.commands().agents().take_lost();
        let mut opened: Vec<(SessionId, TileId)> = Vec::new();
        for Working { seat, .. } in &lost {
            let (session, tile) = (seat.session, seat.tile);
            let widget = match tile_for(seat) {
                Ok(widget) => widget,
                Err(error) => {
                    self.warn(format!("The tile of {} did not open again: {error}", seat.name));
                    continue;
                }
            };
            // the first stands beside the others, the next ones are its tabs
            let at = opened.iter().find(|(of, _)| *of == session).map(|(_, first)| *first);
            let place = if at.is_some() { WidgetPlace::Tab } else { WidgetPlace::Beside };
            let spot = Spot { at: at.map(Beside::Agent), ..Spot::of(place) };
            self.open_in(Some(session), (widget, Some(spot)));
            opened.push((session, tile));
        }
        if let Some(question) = EndQuestion::new(lost) {
            let tiles = opened.into_iter().map(|(_, tile)| tile).collect();
            self.ask_first(ctx, Ending { question, what: Closes::Tiles { tiles, closings: Vec::new() } });
            ctx.request_repaint(); // this frame drew the windows without the tiles
        }
    }

    /// Closes the project of session `id`, asking first about the agents that work in it. The changes that are not saved
    /// are asked about after that.
    pub(super) fn close_project(&mut self, id: SessionId) {
        match self.end_question(Some(id)) {
            Some(question) => self.ask_first(&self.host.main.clone(), Ending { question, what: Closes::Project(id) }),
            None => self.close_session(id),
        }
    }

    /// The agents that work or wait in the project of `session`, or in every one: what closes asks once about them all.
    pub(super) fn working_agents(&self, session: Option<SessionId>) -> Vec<Working> {
        self.session.commands().agents().working(session)
    }

    /// Opens the question of `ending` over the main window. While one is open a second close is dropped, and what it asked
    /// for stays open.
    fn ask_first(&mut self, ctx: &Context, ending: Ending) {
        if self.ending.is_none() {
            self.ending = Some(ending);
            ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Focus);
        }
    }

    /// Draws the open question and does what the person answered. A quit asks about all agents itself.
    fn follow_ending(&mut self, ctx: &Context) {
        self.ending.take_if(|_| self.quitting.is_some());
        let Some(ending) = &self.ending else { return };
        let Some(answer) = ending.question.modal(ctx, ending.what.name()) else {
            return;
        };
        ctx.request_repaint();
        let Some(Ending { what, .. }) = self.ending.take().filter(|_| answer == EndAnswer::End) else {
            return;
        };
        match what {
            Closes::Tiles { tiles, closings } => {
                let goes = tiles.clone();
                self.close_tiles(Arc::new(move |widget| tile_of(widget).is_some_and(|tile| goes.contains(&tile))));
                for tile in tiles {
                    self.session.commands().agents().end(tile);
                }
                self.forget(closings);
            }
            Closes::Project(id) => self.close_session(id),
        }
    }

    /// Closes session `id` in the window that shows it, which asks when it has changes that are not saved.
    fn close_session(&mut self, id: SessionId) {
        self.run_in(Some(id), move |window| window.keeper.close_tab(id));
    }

    /// Closes the tiles of the widgets that `goes`, in every window.
    fn close_tiles(&mut self, goes: Goes) {
        let close = |goes: Goes| move |window: &mut Window| window.shell.retain(move |widget, _| !goes(widget));
        let sent: Vec<bool> = self.windows.iter().map(|own| own.order(close(goes.clone()))).collect();
        if sent.contains(&false) {
            self.warn("A project's window does not answer: its tile stays".to_owned());
        }
        close(goes)(&mut self.main);
    }

    /// Takes the widgets `closed` out of the layout.
    fn forget(&mut self, closed: Vec<Closing>) {
        for closing in closed {
            if let Err(full) = self.opener.close(closing) {
                self.warn(format!("The layout still holds a widget removed: {full}"));
            }
        }
    }
}
