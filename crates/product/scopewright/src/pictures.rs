//! Pictures of the app for its agents (AI-33): the session asks for a tile, a lane or a window, the app takes it from
//! the window's own frame as it is drawn next. Nothing is focused, raised or moved for one: what is not on screen has
//! no picture, and the answer says why.
//!
//! The session asks on a task of its own; the app looks for the tile at its next frame, asks the window for its pixels
//! and the timelines for what they show, and a frame or two later hands over the work of cutting and packing it. A tile
//! that moved meanwhile is taken again, so no picture shows a neighbour.

mod develop;

use eframe::egui;
use egui::{Id, Rect, ViewportId};
use futures_channel::oneshot;
use std::sync::{Arc, Mutex, Weak};
use sw_api::sw_api_types::{SessionId, TrackId};
use sw_api::sw_picture_api::{PictureError, TileNumber};
use sw_commands::{Develop, Framed, Photographer, Terminal, TileSeen, Viewer, Wanted};
use sw_timeline_ui::{Look, Looked, look_at, looked};
use ve_app::Open;
use ve_picture::{Outline, Place, Ticket};
use wire_weaver::call::BoxFuture;
use ww_si::Percent;

use crate::own_tabs;
use crate::window::Window;
use develop::{Cut, develop};

/// Most asks waiting for a frame.
const ASKS_MAX: usize = 8;

/// How often a picture is taken when what it shows moved between the ask and the pixels.
const TRIES_MAX: u8 = 5;

/// The name `AgentWidget` is saved by, also of a tile no program ran in.
const AGENT_WIDGET: &str = "AgentWidget";

/// A picture on its way from the app's next frames.
type Taken = Result<Develop, PictureError>;

/// Where a picture goes; a caller gone meanwhile wants none.
type Answer = oneshot::Sender<Taken>;

/// What the app and its photographer share.
#[derive(Default)]
struct Shared {
    /// The asks for the open tiles, until the next frame answers them.
    listed: Vec<oneshot::Sender<Option<Vec<TileSeen>>>>,
    /// The pictures asked for, until the next frame takes them.
    wanted: Vec<(Order, Answer)>,
}

/// What a picture is asked of.
enum Order {
    /// What the session wants.
    Of(Wanted),
    /// What the person drew a lasso around.
    Lasso(Outline),
}

/// A window of the app as last drawn.
pub(crate) struct Shown<'a> {
    /// The OS window.
    pub(crate) viewport: ViewportId,
    /// The project it shows.
    pub(crate) session: Option<SessionId>,
    /// Its tiles.
    pub(crate) window: &'a Window,
}

/// An open tile and where it is on the screen now.
struct Tile {
    seen: TileSeen,
    place: Option<Place>,
    is_timeline: bool,
}

/// Where an order's picture is to be cut out.
struct Aim {
    window: ViewportId,
    cut: Cut,
    /// The lane of the tile it narrows to.
    lane: Option<(SessionId, TrackId)>,
    title: String,
    scale: Percent<u8>,
}

/// A picture whose pixels are on their way.
struct Taking {
    order: Order,
    answer: Answer,
    aim: Aim,
    ticket: Ticket,
    look: Id,
    /// How often it was taken.
    tries: u8,
}

/// The app's side: it takes at each frame what was asked for since the last one.
pub(crate) struct Pictures {
    shared: Arc<Mutex<Shared>>,
    numbers: Numbers,
    taking: Vec<Taking>,
}

impl Pictures {
    /// The app's side, and the photographer to give the session's commands, which wakes `ctx` at each ask.
    pub(crate) fn new(ctx: &egui::Context) -> (Self, Arc<dyn Photographer>) {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let photographer = AppPhotographer { shared: Arc::downgrade(&shared), ctx: ctx.clone() };
        (Self { shared, numbers: Numbers::default(), taking: Vec::new() }, Arc::new(photographer))
    }

    /// The picture of what `outline` goes around, from the frames to come.
    pub(crate) fn lasso(&self, ctx: &egui::Context, outline: Outline) -> oneshot::Receiver<Taken> {
        order(&self.shared, ctx, Order::Lasso(outline))
    }

    /// Answers the asks since the last frame from `windows` as last drawn, and takes the pictures that came. `named` is
    /// the name of the program in a tile.
    pub(crate) fn frame(&mut self, ctx: &egui::Context, windows: &[Shown<'_>], named: &dyn Fn(sw_agent::TileId) -> Option<String>) {
        let Some(asked) = self.shared.lock().ok().map(|mut shared| std::mem::take(&mut *shared)) else {
            return;
        };
        if asked.listed.is_empty() && asked.wanted.is_empty() && self.taking.is_empty() {
            return;
        }
        let tiles = self.numbers.tiles(ctx, windows, named);
        for answer in asked.listed {
            // an ask that stopped waiting dropped its receiver: there is no one to tell
            let _unheard = answer.send(Some(tiles.iter().map(|tile| tile.seen.clone()).collect()));
        }
        let scene = Scene { ctx, windows, tiles: &tiles };
        let waiting = std::mem::take(&mut self.taking);
        self.taking.extend(waiting.into_iter().filter_map(|taking| scene.go_on(taking)));
        self.taking
            .extend(asked.wanted.into_iter().filter_map(|(order, answer)| scene.start(order, answer, 1)));
    }
}

/// What the app shows as the frame begins.
struct Scene<'a> {
    ctx: &'a egui::Context,
    windows: &'a [Shown<'a>],
    tiles: &'a [Tile],
}

impl Scene<'_> {
    /// Asks for the pixels of `order`; `None` once it is answered with why there are none.
    fn start(&self, order: Order, answer: Answer, tries: u8) -> Option<Taking> {
        if answer.is_canceled() {
            return None;
        }
        let begun = self.aim(&order).and_then(|aim| {
            let ticket = ve_picture::take(self.ctx, aim.window).map_err(develop::why)?;
            Ok((aim, ticket))
        });
        let (aim, ticket) = match begun {
            Ok(begun) => begun,
            Err(why) => {
                let _unheard = answer.send(Err(why));
                return None;
            }
        };
        let look = Id::new(("sw.picture", ticket));
        look_at(self.ctx, look, aim.look());
        Some(Taking { order, answer, aim, ticket, look, tries })
    }

    /// Hands over `taking` once its pixels came; `None` when that is done.
    fn go_on(&self, taking: Taking) -> Option<Taking> {
        let Some(shot) = ve_picture::answer(self.ctx, taking.ticket) else {
            return Some(taking);
        };
        let Taking { order, answer, aim, look, tries, .. } = taking;
        let seen = looked(self.ctx, look);
        let developed = match shot.map_err(develop::why).and_then(|shot| Ok((shot, self.aim(&order)?))) {
            // between the ask and the pixels it stood still: they show it and nothing else
            Ok((shot, now)) if aim.stayed(&now) => aim.narrowed(&seen).map(|(cut, title)| {
                let scale = aim.scale;
                Box::new(move || develop(&shot, &cut, seen, (title, scale))) as Develop
            }),
            Ok(_) if tries < TRIES_MAX => return self.start(order, answer, tries + 1),
            Ok(_) => Err(PictureError::Late),
            Err(why) => Err(why),
        };
        let _unheard = answer.send(developed);
        None
    }

    /// Where `order` is now, when the one who asks may see it.
    fn aim(&self, order: &Order) -> Result<Aim, PictureError> {
        match order {
            Order::Lasso(outline) => Ok(Aim {
                window: outline.window,
                cut: Cut::Lasso(outline.clone()),
                lane: None,
                title: self.under(outline).map_or("Window", |tile| &tile.seen.title).to_owned(),
                scale: Percent::new(100),
            }),
            Order::Of(wanted) => match &wanted.view {
                Framed::Window => Ok(self.window(wanted)),
                Framed::Tile { tile, title } => self.tile(wanted, (*tile, title.as_deref())),
                Framed::Track(track) => self.lane(wanted, *track),
            },
        }
    }

    /// The tile that has the most of `outline`.
    fn under(&self, outline: &Outline) -> Option<&Tile> {
        let shared = |tile: &Tile| {
            let place = tile.place.filter(|place| place.window == outline.window && outline.touches(place.rect))?;
            Some(place.rect.intersect(outline.bounds()).area())
        };
        let under = self.tiles.iter().filter_map(|tile| Some((shared(tile)?, tile)));
        under.max_by(|(a, _), (b, _)| a.total_cmp(b)).map(|(_, tile)| tile)
    }

    /// The window that shows the project of `wanted`: one of its own, else the main one.
    fn window(&self, wanted: &Wanted) -> Aim {
        let own = self.windows.iter().skip(1).find(|shown| shown.session == Some(wanted.session));
        Aim {
            window: own.map_or(ViewportId::ROOT, |shown| shown.viewport),
            cut: Cut::Window,
            lane: None,
            title: "Window".to_owned(),
            scale: wanted.scale,
        }
    }

    /// The tile `number`; with `title`, only while it is headed so.
    fn tile(&self, wanted: &Wanted, (number, title): (TileNumber, Option<&str>)) -> Result<Aim, PictureError> {
        let tile = self.tiles.iter().find(|tile| tile.seen.tile == number).ok_or(PictureError::UnknownTile)?;
        if title.is_some_and(|title| title != tile.seen.short_title()) {
            return Err(PictureError::WrongTitle);
        }
        tile.aim(&wanted.viewer, wanted.scale)
    }

    /// The timeline of the project of `wanted` on screen, whose lane `track` is looked for in what it shows.
    fn lane(&self, wanted: &Wanted, track: TrackId) -> Result<Aim, PictureError> {
        let is_its = |tile: &&Tile| tile.is_timeline && tile.seen.project == Some(wanted.session) && tile.place.is_some();
        let tile = self.tiles.iter().find(is_its).ok_or(PictureError::LaneNotShown)?;
        Ok(Aim {
            lane: Some((wanted.session, track)),
            ..tile.aim(&wanted.viewer, wanted.scale)?
        })
    }
}

impl Tile {
    /// Where it is, when `viewer` may see it.
    fn aim(&self, viewer: &Viewer, scale: Percent<u8>) -> Result<Aim, PictureError> {
        if !viewer.sees(&self.seen) {
            return Err(PictureError::Private);
        }
        let place = self.place.ok_or(PictureError::Hidden)?;
        Ok(Aim {
            window: place.window,
            cut: Cut::Place(place),
            lane: None,
            title: self.seen.title.clone(),
            scale,
        })
    }
}

impl Aim {
    /// What the timelines tell of it.
    fn look(&self) -> Look {
        let (area, layer) = match &self.cut {
            Cut::Window => (Rect::EVERYTHING, None),
            Cut::Place(place) => (place.rect, Some(place.layer)),
            Cut::Lasso(outline) => (outline.bounds(), None),
        };
        let look = Look::new(self.window, area).on_layer(layer);
        match &self.cut {
            Cut::Lasso(outline) => {
                let outline = outline.clone();
                look.inside(move |rect| outline.touches(rect))
            }
            Cut::Window | Cut::Place(_) => look,
        }
    }

    /// Whether it is where it was.
    fn stayed(&self, now: &Self) -> bool {
        match (&self.cut, &now.cut) {
            (Cut::Place(was), Cut::Place(is)) => was.stayed(is),
            _ => self.window == now.window,
        }
    }

    /// What to cut out and its title: the lane it is of alone, found in what the timelines tell.
    fn narrowed(self: &Aim, seen: &[Looked]) -> Result<(Cut, String), PictureError> {
        let (Some((session, track)), Cut::Place(place)) = (self.lane, &self.cut) else {
            return Ok((self.cut.clone(), self.title.clone()));
        };
        let of = seen.iter().filter(|looked| looked.project == session);
        let lane = of.filter_map(|looked| looked.lane(track)).find(|(rect, _)| rect.is_positive());
        let (rect, name) = lane.ok_or(PictureError::LaneNotShown)?;
        Ok((Cut::Place(place.part(rect)), name.to_owned()))
    }
}

/// The numbers of the open tiles.
#[derive(Default)]
struct Numbers {
    /// What tells each tile numbered from the others, and its number.
    given: Vec<(Id, TileNumber)>,
    /// The last one given since the start.
    last: u32,
}

impl Numbers {
    /// The tiles of `windows` with their numbers: a new one gets the next, and that of a closed one is not used again.
    fn tiles(&mut self, ctx: &egui::Context, windows: &[Shown<'_>], named: &dyn Fn(sw_agent::TileId) -> Option<String>) -> Vec<Tile> {
        let all = windows
            .iter()
            .flat_map(|shown| shown.window.shell.open_widgets().map(|open| (shown.viewport, open)));
        let mut given = Vec::new();
        let tiles = all
            .map(|(viewport, open)| {
                let key = key(viewport, &open);
                let known = self.given.iter().find(|(known, _)| *known == key);
                let tile = known.map_or_else(
                    || {
                        self.last = self.last.checked_add(1).expect("no person opens four billion tiles");
                        TileNumber(self.last)
                    },
                    |(_, number)| *number,
                );
                given.push((key, tile));
                tile_of(ctx, &open, (tile, named))
            })
            .collect();
        self.given = given;
        tiles
    }
}

/// What tells the tile `open` of the window `viewport` from every other: its slot, and where it is held, as a desk laid
/// out anew counts its slots again.
pub(crate) fn key(viewport: ViewportId, open: &Open<'_>) -> Id {
    let held = core::ptr::from_ref(open.widget).cast::<()>().addr();
    Id::new((viewport, open.owner, open.page, open.slot.0, open.widget.typetag_name(), held))
}

/// The tile `open` with its number.
fn tile_of(ctx: &egui::Context, open: &Open<'_>, (tile, named): (TileNumber, &dyn Fn(sw_agent::TileId) -> Option<String>)) -> Tile {
    let widget = open.widget;
    let place = open.frame.place(ctx);
    let terminal = (widget.typetag_name() == AGENT_WIDGET).then(|| sw_agent_ui::tile_of(widget).map_or(Terminal::Unused, Terminal::Of));
    let title = match terminal {
        None => widget.widget_text().text().to_owned(),
        // a program heads its own terminal, and changes that at any time: the person is asked by the name of the agent
        Some(Terminal::Of(of)) => named(of).unwrap_or_else(|| widget.base_title().to_owned()),
        Some(Terminal::Unused) => widget.base_title().to_owned(),
    };
    let project = own_tabs::project_of(widget);
    Tile {
        seen: TileSeen {
            tile,
            project: own_tabs::session_of(project.as_deref().unwrap_or(open.owner)),
            title,
            terminal,
            is_shown: place.is_some(),
        },
        place,
        is_timeline: sw_timeline_ui::is_timeline(widget),
    }
}

/// Puts `wanted` among the pictures of `shared` and wakes `ctx` for it.
fn order(shared: &Mutex<Shared>, ctx: &egui::Context, wanted: Order) -> oneshot::Receiver<Taken> {
    let (answer, answered) = oneshot::channel();
    let refused = match shared.lock() {
        Ok(mut shared) if shared.wanted.len() < ASKS_MAX => {
            shared.wanted.push((wanted, answer));
            None
        }
        Ok(_) | Err(_) => Some(answer),
    };
    if let Some(answer) = refused {
        let _unheard = answer.send(Err(PictureError::Busy));
    }
    ctx.request_repaint();
    answered
}

/// The session's side: the `picture` commands reach the app's windows through it.
struct AppPhotographer {
    shared: Weak<Mutex<Shared>>,
    ctx: egui::Context,
}

impl Photographer for AppPhotographer {
    fn tiles(&self) -> BoxFuture<'static, Option<Vec<TileSeen>>> {
        let (answer, answered) = oneshot::channel();
        if let Some(shared) = self.shared.upgrade()
            && let Ok(mut shared) = shared.lock()
            && shared.listed.len() < ASKS_MAX
        {
            shared.listed.push(answer);
        }
        self.ctx.request_repaint();
        Box::pin(async move { answered.await.ok().flatten() })
    }

    fn photograph(&self, wanted: Wanted) -> BoxFuture<'static, Taken> {
        let answered = self.shared.upgrade().map(|shared| order(&shared, &self.ctx, Order::Of(wanted)));
        Box::pin(async move {
            match answered {
                // the app went away with the ask
                Some(answered) => answered.await.unwrap_or(Err(PictureError::Late)),
                None => Err(PictureError::Late),
            }
        })
    }
}
