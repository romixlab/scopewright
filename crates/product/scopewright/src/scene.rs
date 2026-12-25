//! What the windows of the app show now. Each window runs on a thread of its own and holds its own tiles, so it tells the
//! others of them at the end of its frame; the pictures (AI-33) and the lassos (AI-34) go by it.

use eframe::egui;
use egui::emath::GuiRounding as _;
use egui::{Context, Id, ViewportId};
use sw_across::{Across, WindowId};
use sw_agent::TileId;
use sw_api::sw_api_types::SessionId;
use sw_api::sw_items::area_note::AreaNoteOwned;
use sw_api::sw_picture_api::TileNumber;
use sw_commands::{Commands, Terminal, TileSeen};
use sw_panels::tile::{Is, Told, tiles_told};
use ve_app::Open;
use ve_app::prelude::Widget;
use ve_picture::{Outline, Place};

use crate::context::{self, Of};
use crate::note_tiles as tiles;
use crate::own_tabs;
use crate::pages::Page;
use crate::window::Window;

/// The name `AgentWidget` is saved by, also of a tile no program ran in.
const AGENT_WIDGET: &str = "AgentWidget";

/// What an outline was drawn on, a tile where it is now or else a page: it is shown while that is.
pub(crate) type Ground = Id;

/// An open tile.
#[derive(Clone)]
pub(crate) struct Tile {
    /// What the app tells an agent of it.
    pub(crate) seen: TileSeen,
    /// Where it is on the screen, when it is there.
    pub(crate) place: Option<Place>,
    pub(crate) is_timeline: bool,
    /// What tells it from every other tile.
    key: Id,
    /// The name its kind is saved by.
    kind: &'static str,
}

impl Tile {
    /// It where it is now: one that moved is another ground, as an outline stays.
    pub(crate) fn ground(&self) -> Option<Ground> {
        let at = self.place?.rect.round_ui();
        Some(Id::new((self.key, [at.min.x, at.min.y, at.max.x, at.max.y].map(f32::to_bits))))
    }

    /// The agent in it.
    pub(crate) fn agent(&self) -> Option<TileId> {
        match self.seen.terminal {
            Some(Terminal::Of(tile)) => Some(tile),
            _ => None,
        }
    }
}

/// A window as it was drawn last.
#[derive(Clone)]
pub(crate) struct Shown {
    pub(crate) id: WindowId,
    /// The window in its context.
    pub(crate) viewport: ViewportId,
    /// The project it shows; `None` for the window of a tile.
    pub(crate) session: Option<SessionId>,
    /// The main window, not a project's or a tile's.
    pub(crate) is_main: bool,
    /// The page it is on.
    pub(crate) page: Ground,
    /// The kinds of the tiles of the desk in front, those in windows of their own too.
    kinds: Vec<&'static str>,
    pub(crate) tiles: Vec<Tile>,
}

impl Shown {
    /// The tile that has the most of `outline`, drawn in this window.
    pub(crate) fn under(&self, outline: &Outline) -> Option<&Tile> {
        let shared = |tile: &Tile| {
            let place = tile.place.filter(|place| outline.touches(place.rect))?;
            Some(place.rect.intersect(outline.bounds()).area())
        };
        let under = self.tiles.iter().filter_map(|tile| Some((shared(tile)?, tile)));
        under.max_by(|(a, _), (b, _)| a.total_cmp(b)).map(|(_, tile)| tile)
    }
}

/// The windows, and the last number given to a tile since the start.
#[derive(Default)]
struct Scene {
    windows: Vec<Shown>,
    last: u32,
}

impl Scene {
    /// Takes what a window shows now. A new tile gets the next number, and that of a closed one is not used again.
    fn tell(&mut self, mut shown: Shown) {
        let of_window = self.windows.iter_mut().find(|window| window.id == shown.id);
        let before = of_window.as_ref().map_or(&[][..], |window| &window.tiles);
        for tile in &mut shown.tiles {
            let known = before.iter().find(|known| known.key == tile.key).map(|known| known.seen.tile);
            tile.seen.tile = known.unwrap_or_else(|| {
                self.last = self.last.checked_add(1).expect("no person opens four billion tiles");
                TileNumber(self.last)
            });
        }
        match of_window {
            Some(window) => *window = shown,
            None => self.windows.push(shown),
        }
    }

    /// Gives a tile in a window of its own, which shows the project in front, the one of the window whose desk has it.
    fn settle_projects(&mut self) {
        let desks: Vec<_> = self.windows.iter().filter_map(|w| Some((w.session?, w.kinds.clone()))).collect();
        for window in self.windows.iter_mut().filter(|window| window.session.is_none()) {
            for tile in window.tiles.iter_mut().filter(|tile| tile.seen.project.is_none()) {
                let kind = tile.kind;
                tile.seen.project = desks.iter().find(|(_, kinds)| kinds.contains(&kind)).map(|(session, _)| *session);
            }
        }
    }
}

/// The windows open now, each as it was drawn last, the main one first.
pub(crate) fn windows(ctx: &Context) -> Vec<Shown> {
    let across = Across::of(ctx);
    let known: Vec<WindowId> = across.with(|scene: &mut Scene| scene.windows.iter().map(|window| window.id).collect());
    // asked without the lock: it reads the other windows' contexts
    let open = across.passes(ctx, &known);
    across.with(|scene: &mut Scene| {
        scene
            .windows
            .retain(|window| !known.contains(&window.id) || open.iter().any(|(id, _)| *id == window.id));
        scene.settle_projects();
        let mut windows = scene.windows.clone();
        windows.sort_by_key(|window| !window.is_main);
        windows
    })
}

/// The window `ctx` draws, as it was drawn last.
pub(crate) fn own(ctx: &Context) -> Option<Shown> {
    let own = WindowId::of(ctx);
    Across::of(ctx).with(|scene: &mut Scene| scene.windows.iter().find(|window| window.id == own).cloned())
}

/// Which window tells of itself.
pub(crate) struct Teller<'a> {
    pub(crate) id: WindowId,
    pub(crate) viewport: ViewportId,
    pub(crate) session: Option<SessionId>,
    pub(crate) is_main: bool,
    pub(crate) commands: &'a Commands,
}

/// Tells the others what `window` shows, at the end of its frame.
pub(crate) fn tell(ctx: &Context, teller: &Teller<'_>, window: &Window) {
    let named = |tile| name_of(teller.commands, tile);
    let tiles = window.shell.open_widgets().map(|open| of_open(ctx, &open, (teller.viewport, &named)));
    let on_pages = || Page::ALL.into_iter().flat_map(|page| window.shell.page_widgets(page.key()));
    let shown = Shown {
        id: teller.id,
        viewport: teller.viewport,
        session: teller.session,
        is_main: teller.is_main,
        page: Id::new((teller.session, window.page().key())),
        kinds: on_pages().map(|widget| widget.typetag_name()).collect(),
        tiles: tiles.collect(),
    };
    tiles::use_tiles(ctx, teller.commands);
    tell_noted(ctx, |note| {
        let shows = |widget: &dyn Widget| context::is_noted_by(note, widget);
        on_pages().any(shows) || window.shell.open_widgets().any(|open| shows(open.widget))
    });
    Across::of(ctx).with(|scene: &mut Scene| scene.tell(shown));
}

/// Tells the cards of comments which of the tiles they name `is_here`, in the window `ctx` draws.
fn tell_noted(ctx: &Context, is_here: impl Fn(&AreaNoteOwned) -> bool) {
    let asked = tiles::asked(ctx);
    if !asked.is_empty() {
        let shown: Vec<bool> = asked.iter().map(is_here).collect();
        tiles::tell(ctx, &asked, &shown);
    }
}

/// Tells the others of the tiles in the window `ctx` draws, one of tiles alone, at the end of its frame.
pub(crate) fn tell_tiles(ctx: &Context, commands: &Commands) {
    let named = |tile| name_of(commands, tile);
    // taken once a frame: a second call finds none
    let told = tiles_told(ctx);
    tiles::use_tiles(ctx, commands);
    tell_noted(ctx, |note| {
        let shows = |told: &Told| context::is_noted(note, (told.kind, &told.title, told.base_title), || told.saved.clone());
        told.iter().any(shows)
    });
    let shown = Shown {
        id: WindowId::of(ctx),
        viewport: ctx.viewport_id(),
        session: None,
        is_main: false,
        page: Id::new(("sw.tiles", WindowId::of(ctx))),
        kinds: Vec::new(),
        tiles: told.into_iter().map(|told| of_told(ctx, told, &named)).collect(),
    };
    Across::of(ctx).with(|scene: &mut Scene| scene.tell(shown));
}

/// The name of the agent in `tile`.
fn name_of(commands: &Commands, tile: TileId) -> Option<String> {
    commands.agents().seats().into_iter().find(|seat| seat.tile == tile).map(|seat| seat.name)
}

/// The title of a tile: a program heads its own terminal, and changes that at any time, so the person is asked by the name
/// of the agent.
fn title_of(terminal: Option<Terminal>, title: &str, base: &str, named: &dyn Fn(TileId) -> Option<String>) -> String {
    match terminal {
        None => title.to_owned(),
        Some(Terminal::Of(of)) => named(of).unwrap_or_else(|| base.to_owned()),
        Some(Terminal::Unused) => base.to_owned(),
    }
}

/// The tile `open` of the window `viewport`. Its key holds its slot, and where it is held, as a desk laid out anew counts
/// its slots again.
fn of_open(ctx: &Context, open: &Open<'_>, (viewport, named): (ViewportId, &dyn Fn(TileId) -> Option<String>)) -> Tile {
    let widget = open.widget;
    let held = core::ptr::from_ref(widget).cast::<()>().addr();
    let place = open.frame.place(ctx);
    let terminal = (widget.typetag_name() == AGENT_WIDGET).then(|| sw_agent_ui::tile_of(widget).map_or(Terminal::Unused, Terminal::Of));
    let project = own_tabs::project_of(widget);
    let (kind, base_title) = (widget.typetag_name(), widget.base_title());
    let title = title_of(terminal, widget.widget_text().text(), base_title, named);
    if let Some(place) = &place {
        let of = Of { place, kind, title: &title, base_title };
        context::tell(ctx, &of, || serde_json::to_value(widget).ok());
    }
    Tile {
        seen: TileSeen {
            tile: TileNumber(0),
            project: own_tabs::session_of(project.as_deref().unwrap_or(open.owner)),
            title,
            terminal,
            is_shown: place.is_some(),
        },
        place,
        is_timeline: sw_timeline_ui::is_timeline(widget),
        key: Id::new((viewport, open.owner, open.page, open.slot.0, kind, held)),
        kind,
    }
}

/// The tile `told` in its own window.
fn of_told(ctx: &Context, told: Told, named: &dyn Fn(TileId) -> Option<String>) -> Tile {
    let terminal = match told.is {
        Is::Agent(tile) => Some(tile.map_or(Terminal::Unused, Terminal::Of)),
        Is::Panel | Is::Timeline => None,
    };
    let is_timeline = told.is == Is::Timeline;
    let owner = told.owner.filter(|_| !is_timeline);
    let title = title_of(terminal, &told.title, told.base_title, named);
    let of = Of {
        place: &told.place,
        kind: told.kind,
        title: &title,
        base_title: told.base_title,
    };
    context::tell(ctx, &of, || told.saved.clone());
    Tile {
        seen: TileSeen {
            tile: TileNumber(0),
            project: owner.as_deref().and_then(own_tabs::session_of),
            title,
            terminal,
            is_shown: true,
        },
        place: Some(told.place),
        is_timeline,
        key: Id::new((told.place.window, told.place.root, told.kind)),
        kind: told.kind,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::RawInput;
    use std::sync::Arc;
    use sw_api::sw_api_types::cut_text;
    use sw_areas_ui::comment::Tiles;
    use sw_devices_ui::DevicesWidget;

    /// A frame of a window that shows the tile of `widget` alone.
    fn frame(ctx: &Context, commands: &Commands, widget: &dyn Widget) {
        let mut drawn = ctx.run_ui(RawInput::default(), |ui| {
            sw_panels::tile::tell(ui, widget, Is::Panel);
            tell_tiles(ui.ctx(), commands);
        });
        drawn.textures_delta.clear();
    }

    /// A note about `widget`, which names no source.
    fn note(widget: &dyn Widget, kind: &str) -> AreaNoteOwned {
        AreaNoteOwned {
            kind: cut_text(kind),
            title: cut_text(widget.widget_text().text()),
            source: None,
            context: cut_text(""),
        }
    }

    #[test]
    fn a_window_of_tiles_tells_its_tile_while_comments_ask() {
        let (ctx, widget) = (Context::default(), DevicesWidget::default());
        let session = crate::session::Session::new("roman", [1; 16]);
        let draw = || frame(&ctx, session.commands(), &widget);
        // the first frame has the tiles told from the next one on
        draw();
        draw();
        let tiles = || own(&ctx).expect("the window told").tiles.len();
        assert_eq!(tiles(), 1, "no comment asks");

        let cards = egui::Id::new("sw_areas_ui.comment.tiles");
        let asks: Arc<dyn Tiles> = ctx.data(|data| data.get_temp(cards)).expect("the cards of the window ask the app");
        let notes = [note(&widget, "decoders"), note(&widget, "devices"), note(&widget, "devices of old")];
        for note in &notes {
            assert!(!asks.is_open(note), "the window did not answer yet");
        }
        draw();
        assert_eq!(notes.each_ref().map(|note| asks.is_open(note)), [false, true, false], "past the first note too");
        assert_eq!(tiles(), 1, "the tile is told to the lassos too");
    }
}
