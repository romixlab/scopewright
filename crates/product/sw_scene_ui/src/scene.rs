//! What the windows of the app show now.
//!
//! Each window runs on a thread of its own and holds its own tiles, so it tells the others of them at the end of its
//! frame; the pictures (AI-33), the drawn areas (AI-34) and the commands that arrange the tiles (PLAT-9) go by it.

mod desks;
mod named;

use egui::emath::GuiRounding as _;
use egui::{Context, Id, ViewportId};
use std::collections::BTreeSet;
use sw_across::{Across, WindowId};
use sw_agent::TileId;
use sw_api::sw_api_types::{SessionId, TileNumber, WidgetRefOwned};
use sw_api::sw_items::area_note::AreaNoteOwned;
use sw_commands::{Commands, DeskKey, Order, Terminal, TileHere, TileSeen, TilesTold};
use sw_layouts::tiles::Tiles;
use sw_panels::Closing;
use sw_panels::tile::{Is, Told, give_numbers, held, tiles_told};
use ve_app::prelude::Widget;
use ve_app::{Grid, Open, Shell, TileKey};
use ve_picture::{Outline, Place};

use crate::context::{self, Of};
use crate::note_tiles as tiles;
use desks::DeskHere;
pub use desks::{project_of, session_of};
use named::Names;

/// What an outline was drawn on, a tile where it is now or else a page: it is shown while that is.
pub type Ground = Id;

/// An open tile.
#[derive(Clone)]
pub struct Tile {
    /// What the app tells an agent of it.
    pub seen: TileSeen,
    /// Where it is on the screen, when it is there.
    pub place: Option<Place>,
    /// Whether it is a timeline.
    pub is_timeline: bool,
    /// What tells it from every other tile.
    pub(crate) key: TileKey,
    /// Where its widget is held in memory.
    pub(crate) held: usize,
    /// The name its kind is saved by.
    pub(crate) kind: &'static str,
}

impl Tile {
    /// It where it is now: one that moved is another ground, as an outline stays.
    pub fn ground(&self) -> Option<Ground> {
        let at = self.place?.rect.round_ui();
        Some(Id::unique((self.key, [at.min.x, at.min.y, at.max.x, at.max.y].map(f32::to_bits))))
    }

    /// The agent in it.
    pub fn agent(&self) -> Option<TileId> {
        match self.seen.terminal {
            Some(Terminal::Of(tile)) => Some(tile),
            _ => None,
        }
    }
}

/// A window as it was drawn last.
#[derive(Clone)]
pub struct Shown {
    pub id: WindowId,
    /// The window in its context.
    pub(crate) viewport: ViewportId,
    /// The project it shows; `None` for the window of a tile.
    pub session: Option<SessionId>,
    /// The main window, not a project's or a tile's.
    pub(crate) is_main: bool,
    /// The page it is on.
    pub page: Ground,
    /// The pass of the window it is drawn inside of, for a project's window drawn in the main one: that is how to tell that it
    /// closed.
    inside: Option<u64>,
    /// The desks it holds, whose tiles may be in windows of their own too.
    desks: Vec<DeskHere>,
    /// The tiles in it, drawn or not.
    pub tiles: Vec<Tile>,
    /// The tiles that were drawn in its last pass and closed at the end of it: they are on its picture.
    pub(crate) gone: Vec<Tile>,
    /// Where its last pass showed what a camera sees now, in a tile or beside them (CAM-4).
    pub(crate) previews: Vec<Place>,
}

impl Shown {
    /// The tile that has the most of `outline`, drawn in this window.
    pub fn under(&self, outline: &Outline) -> Option<&Tile> {
        let shared = |tile: &Tile| {
            let place = tile.place.filter(|place| outline.touches(place.rect))?;
            Some(place.rect.intersect(outline.bounds()).area())
        };
        let under = self.tiles.iter().filter_map(|tile| Some((shared(tile)?, tile)));
        under.max_by(|(a, _), (b, _)| a.total_cmp(b)).map(|(_, tile)| tile)
    }
}

/// The windows, and what their tiles are called.
#[derive(Default)]
struct Scene {
    windows: Vec<Shown>,
    names: Names,
    /// The windows that closed, for the main one to tell the commands.
    closed: Vec<sw_commands::Teller>,
}

impl Scene {
    /// Every tile open now, drawn or not.
    fn open(&self) -> BTreeSet<TileKey> {
        let drawn = self.windows.iter().flat_map(|window| window.tiles.iter().map(|tile| tile.key));
        let on_desks = self.windows.iter().flat_map(|window| window.desks.iter().flat_map(DeskHere::tiles));
        drawn.chain(on_desks).collect()
    }

    /// Takes what a window shows now; what it is to tell the commands. `widgets` are the widgets of its tiles it can look into,
    /// in their order.
    fn tell(&mut self, shown: Shown, widgets: &[&dyn Widget], now: f64) -> TilesTold {
        let id = shown.teller();
        let at = self.windows.iter().position(|window| window.teller() == id).unwrap_or(self.windows.len());
        if at < self.windows.len() {
            self.windows[at] = shown;
        } else {
            self.windows.push(shown);
        }
        let open = self.open();
        let (window, names) = (&mut self.windows[at], &mut self.names);
        for tile in &mut window.tiles {
            tile.seen.tile = names.number(tile.key, &open);
            names.draws(tile.key, (tile.held, tile.kind));
        }
        for tile in window.desks.iter().flat_map(DeskHere::tiles) {
            names.number(tile, &open);
        }
        let mut missing = names.missing(&open, now);
        for (tile, widget) in window.tiles.iter().zip(widgets) {
            names.look(tile.key, *widget, &mut missing);
        }
        let size = |tile: &Tile| {
            let drawn = tile.place.map(|place| desks::in_points(place.rect.size()));
            window.desks.iter().find_map(|desk| desk.size(tile.key)).or(drawn)
        };
        let here = |tile: &Tile| TileHere {
            seen: tile.seen.clone(),
            widget: names.widget(tile.key).cloned(),
            size: size(tile),
        };
        TilesTold {
            tiles: window.tiles.iter().map(here).collect(),
            desks: window.desks.iter().map(|desk| desk.told(|tile| names.known(tile))).collect(),
        }
    }

    /// The desk that has the tile `key`.
    fn desk_with(&self, key: TileKey) -> Option<&DeskKey> {
        let mut desks = self.windows.iter().flat_map(|window| &window.desks);
        desks.find(|desk| desk.tiles().any(|tile| tile == key)).map(DeskHere::key)
    }

    /// Gives a tile in a window of its own, which shows the project in front, the one whose desk has it.
    fn settle_projects(&mut self) {
        for index in 0..self.windows.len() {
            let settled: Vec<Option<SessionId>> = {
                let tiles = self.windows[index].tiles.iter();
                tiles.map(|tile| tile.seen.project.or_else(|| Some(self.desk_with(tile.key)?.session))).collect()
            };
            for (tile, project) in self.windows[index].tiles.iter_mut().zip(settled) {
                tile.seen.project = project;
            }
        }
    }
}

impl Shown {
    /// What the commands know it by. One drawn inside the main window has that one's `id` and a viewport of its own.
    fn teller(&self) -> sw_commands::Teller {
        sw_commands::Teller(Id::unique((self.id, self.viewport)).value())
    }
}

/// How many passes of the main window a window drawn inside it may miss before it counts as closed.
const MISSED_MAX: u64 = 2;

/// Lists each tile once: one in a window of its own may be told by that window and by the one whose desk has it.
fn told_once(windows: &mut [Shown]) {
    let drawn: BTreeSet<TileNumber> = {
        let tiles = windows.iter().flat_map(|window| &window.tiles);
        tiles.filter(|tile| tile.place.is_some()).map(|tile| tile.seen.tile).collect()
    };
    let mut seen = BTreeSet::new();
    for window in windows {
        window.tiles.retain(|tile| {
            let number = tile.seen.tile;
            (tile.place.is_some() || !drawn.contains(&number)) && seen.insert(number)
        });
    }
}

/// Forgets the windows that closed.
fn forget_closed(ctx: &Context) {
    let across = Across::of(ctx);
    let known: Vec<WindowId> = across.with(|scene: &mut Scene| scene.windows.iter().map(|window| window.id).collect());
    // asked without the lock: it reads the other windows' contexts
    let open = across.passes(ctx, &known);
    across.with(|scene: &mut Scene| {
        let is_open = |window: &Shown| {
            let pass = open.iter().find(|(id, _)| *id == window.id).map(|(_, pass)| *pass);
            pass.is_some_and(|pass| window.inside.is_none_or(|drawn| pass <= drawn + MISSED_MAX))
        };
        let closed: Vec<Shown> = scene.windows.extract_if(.., |window| known.contains(&window.id) && !is_open(window)).collect();
        scene.closed.extend(closed.iter().map(Shown::teller));
    });
}

/// The windows open now, each as it was drawn last, the main one first.
pub fn windows(ctx: &Context) -> Vec<Shown> {
    forget_closed(ctx);
    Across::of(ctx).with(|scene: &mut Scene| {
        scene.settle_projects();
        let mut windows = scene.windows.clone();
        windows.sort_by_key(|window| !window.is_main);
        told_once(&mut windows);
        windows
    })
}

/// The tile `number` and the project whose desk has it.
pub fn tile(ctx: &Context, number: TileNumber) -> Option<(TileKey, SessionId)> {
    Across::of(ctx).with(|scene: &mut Scene| {
        let key = scene.names.tile(number)?;
        Some((key, scene.desk_with(key)?.session))
    })
}

/// Notes that `opened`, the widget `named` of the layout, opens in one of the windows.
pub fn note_opened(ctx: &Context, opened: &dyn Widget, named: WidgetRefOwned) {
    let now = sw_across::time(ctx);
    Across::of(ctx).with(|scene: &mut Scene| scene.names.opens(opened, named, now));
}

/// Notes the widgets of the current layout.
pub fn note_layout(ctx: &Context, layout: &[WidgetRefOwned]) {
    Across::of(ctx).with(|scene: &mut Scene| scene.names.set_layout(layout));
}

/// Where in memory the tile of `widget` of the layout is held, and the agent in it; `None` when no tile shows it.
pub fn showing(ctx: &Context, widget: &WidgetRefOwned) -> Option<(usize, Option<TileId>)> {
    Across::of(ctx).with(|scene: &mut Scene| {
        let mut tiles = scene.windows.iter().flat_map(|window| &window.tiles);
        let shown = tiles.find(|tile| scene.names.widget(tile.key) == Some(widget));
        shown.map(|tile| (tile.held, tile.agent())).or_else(|| Some((scene.names.opening(widget)?, None)))
    })
}

/// The widget of the layout that `closing` is, by its own tile: of several of its kind on one source, that one. `None` when
/// the layout does not have it, or has only one that another tile shows.
pub fn closing(ctx: &Context, closing: &Closing) -> Option<WidgetRefOwned> {
    let own = Across::of(ctx).with(|scene: &mut Scene| {
        let mut tiles = scene.windows.iter().flat_map(|window| &window.tiles);
        let tile = tiles.find(|tile| tile.held == closing.held());
        let shown = tile.and_then(|tile| scene.names.widget(tile.key));
        shown.or_else(|| scene.names.opening_at(closing.held())).cloned()
    });
    own.or_else(|| showing(ctx, &closing.widget).is_none().then(|| closing.widget.clone()))
}

/// The tiles of `order` as the shell of its window takes them.
pub fn grids(ctx: &Context, order: &Order) -> Vec<Grid> {
    Across::of(ctx).with(|scene: &mut Scene| desks::grids_of(&order.tiles, &|number| scene.names.tile(number).map(|key| key.slot)))
}

/// The tiles of the desk `key` as its window told them last.
pub fn tiles_on(ctx: &Context, key: &DeskKey) -> Option<Tiles> {
    Across::of(ctx).with(|scene: &mut Scene| {
        let mut desks = scene.windows.iter().flat_map(|window| &window.desks);
        Some(desks.find(|desk| desk.is(key))?.told(|tile| scene.names.known(tile)).tiles)
    })
}

/// The window `ctx` draws, as it was drawn last; of several drawn in one, the one that told last.
pub fn own(ctx: &Context) -> Option<Shown> {
    let key = told_last(WindowId::of(ctx));
    let told: sw_commands::Teller = ctx.data(|data| data.get_temp(key))?;
    Across::of(ctx).with(|scene: &mut Scene| scene.windows.iter().find(|window| window.teller() == told).cloned())
}

/// Which window tells of itself.
pub struct Teller<'a> {
    pub id: WindowId,
    /// The window in its context.
    pub viewport: ViewportId,
    /// The project it shows.
    pub session: Option<SessionId>,
    /// The main window, not a project's.
    pub is_main: bool,
    /// The commands of its own connection.
    pub commands: &'a Commands,
    /// The tiles on its screen as its shell drew them, from [drawn]; none where it drew nothing.
    pub drawn: Vec<Tile>,
}

/// The tiles on the screen of the window `ctx` draws, once its `shell` drew them and before anything closes one.
pub fn drawn(ctx: &Context, commands: &Commands, shell: &Shell) -> Vec<Tile> {
    let named = |tile| name_of(commands, tile);
    let on_screen = shell.open_widgets().filter(|open| open.frame.place(ctx).is_some());
    on_screen.map(|open| of_open(ctx, &open, &named)).collect()
}

/// Tells the others and the commands what a window shows, its `shell` on `page` of `pages`, at the end of its frame.
///
/// The pages are the keys the shell knows them by.
pub fn tell(ctx: &Context, mut teller: Teller<'_>, (shell, page, pages): (&Shell, &str, &[&str])) {
    let named = |tile| name_of(teller.commands, tile);
    let on_pages = || pages.iter().flat_map(|page| shell.page_widgets(page));
    let open: Vec<Open<'_>> = shell.open_widgets().collect();
    let widgets: Vec<&dyn Widget> = open.iter().map(|open| open.widget).collect();
    let mut gone = core::mem::take(&mut teller.drawn);
    gone.retain(|tile| open.iter().all(|open| open.tile != tile.key));
    let shown = Shown {
        gone,
        id: teller.id,
        viewport: teller.viewport,
        session: teller.session,
        is_main: teller.is_main,
        inside: (teller.id != WindowId::at(ctx, teller.viewport)).then(|| ctx.cumulative_pass_nr()),
        page: Id::unique((teller.session, page)),
        desks: DeskHere::all(shell),
        previews: sw_panels::preview::drawn(ctx),
        tiles: open.iter().map(|open| of_open(ctx, open, &named)).collect(),
    };
    for (tile, widget) in shown.tiles.iter().zip(&widgets) {
        tell_context(ctx, *widget, tile);
    }
    tiles::use_tiles(ctx, teller.commands);
    tell_noted(ctx, |note| {
        let shows = |widget: &dyn Widget| context::is_noted_by(note, widget);
        on_pages().any(shows) || widgets.iter().any(|widget| shows(*widget))
    });
    tell_shown(ctx, teller.commands, (shown, &widgets));
    if teller.is_main {
        forget_closed(ctx);
        let closed = Across::of(ctx).with(|scene: &mut Scene| core::mem::take(&mut scene.closed));
        for window in closed {
            teller.commands.tell_tiles(window, None);
        }
    }
}

/// Tells the cards of comments which of the tiles they name `is_here`, in the window `ctx` draws.
fn tell_noted(ctx: &Context, is_here: impl Fn(&AreaNoteOwned) -> bool) {
    let asked = tiles::asked(ctx);
    if !asked.is_empty() {
        let shown: Vec<bool> = asked.iter().map(is_here).collect();
        tiles::tell(ctx, &asked, &shown);
    }
}

/// Where the context of a window keeps which one drawn in `window` told last: a project's window may be drawn inside the
/// main one.
fn told_last(window: WindowId) -> Id {
    Id::unique(("sw.scene.told", window))
}

fn tell_shown(ctx: &Context, commands: &Commands, (shown, widgets): (Shown, &[&dyn Widget])) {
    let (id, now) = (shown.teller(), sw_across::time(ctx));
    ctx.data_mut(|data| data.insert_temp(told_last(shown.id), id));
    let keys: Vec<TileKey> = shown.tiles.iter().map(|tile| tile.key).collect();
    let told = Across::of(ctx).with(|scene: &mut Scene| scene.tell(shown, widgets, now));
    give_numbers(ctx, keys.into_iter().zip(told.tiles.iter().map(|tile| tile.seen.tile)));
    commands.tell_tiles(id, Some(told));
}

/// Tells the others and the commands of the tiles in the window `ctx` draws, one of tiles alone, at the end of its frame.
pub fn tell_tiles(ctx: &Context, commands: &Commands) {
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
        inside: None,
        page: Id::unique(("sw.tiles", WindowId::of(ctx))),
        tiles: told.into_iter().map(|told| of_told(ctx, told, &named)).collect(),
        desks: Vec::new(),
        // they told of themselves as they were drawn
        gone: Vec::new(),
        previews: sw_panels::preview::drawn(ctx),
    };
    tell_shown(ctx, commands, (shown, &[]));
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

/// Tells the areas of the open `widget`, the tile `tile`: once a pass, else an area holds it twice.
fn tell_context(ctx: &Context, widget: &dyn Widget, tile: &Tile) {
    if let Some(place) = &tile.place {
        let of = Of {
            place,
            kind: tile.kind,
            title: &tile.seen.title,
            base_title: widget.base_title(),
        };
        context::tell(ctx, &of, || serde_json::to_value(widget).ok());
    }
}

/// The tile `open`.
fn of_open(ctx: &Context, open: &Open<'_>, named: &dyn Fn(TileId) -> Option<String>) -> Tile {
    let widget = open.widget;
    let place = open.frame.place(ctx);
    let terminal = sw_agent_ui::is_agent(widget).then(|| sw_agent_ui::tile_of(widget).map_or(Terminal::Unused, Terminal::Of));
    let project = project_of(widget);
    let title = title_of(terminal, widget.widget_text().text(), widget.base_title(), named);
    Tile {
        seen: TileSeen {
            tile: TileNumber(0),
            project: session_of(project.as_deref().unwrap_or(open.owner)),
            title,
            terminal,
            is_shown: place.is_some(),
        },
        place,
        is_timeline: sw_timeline_ui::is_timeline(widget),
        key: open.tile,
        held: held(widget),
        kind: widget.typetag_name(),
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
            project: owner.as_deref().and_then(session_of),
            title,
            terminal,
            is_shown: true,
        },
        place: Some(told.place),
        is_timeline,
        key: told.key,
        held: told.held,
        kind: told.kind,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::RawInput;
    use std::sync::Arc;
    use sw_actors::{Actors, Settings};
    use sw_api::sw_api_types::cut_text;
    use sw_areas_ui::comment::Tiles;
    use sw_devices_ui::DevicesWidget;
    use sw_session_host::{Clock as _, SystemClock, Threads};
    use ve_app::SlotId;
    use ve_widget::ve_frame::note_drawn;

    /// A frame of a window that shows the tile of `widget` alone.
    fn frame(ctx: &Context, commands: &Commands, widget: &dyn Widget) {
        let mut drawn = ctx.run_ui(RawInput::default(), |ui| {
            note_drawn(ui.ctx(), TileKey { desk: 1, slot: SlotId(0) });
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
        let clock = Arc::new(SystemClock::new());
        let actors = Actors::new("roman", Settings::default(), clock.now()).expect("the person joins");
        let commands = Commands::new(Arc::new(actors), clock, Arc::new(Threads), [1; 16]);
        let draw = || frame(&ctx, &commands, &widget);
        // the first frame has the tiles told from the next one on
        draw();
        draw();
        let tiles = || own(&ctx).expect("the window told").tiles.len();
        assert_eq!(tiles(), 1, "no comment asks");

        let cards = egui::Id::unique("sw_areas_ui.comment.tiles");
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
