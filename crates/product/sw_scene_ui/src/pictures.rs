//! Pictures of the app for its agents (AI-33): the session asks for a tile, a lane or a window, the app takes it from
//! the window's own frame as it is drawn next.
//!
//! Nothing is focused, raised or moved for one: what is not on screen has no picture, and the answer says why.
//!
//! The session asks on a task of its own; the app looks for the tile at its next frame and sends the ask to the window
//! that shows it. A lane over a span and an XY view at a time are drawn for the picture alone, off screen (module `alone`).
//! The window that shows a tile takes its own pixels, asks its timelines what they show, and a frame or two later hands over the
//! work of cutting and packing it; an SVG is made of the shapes of that frame (module `vector`). A tile that moved meanwhile is
//! taken again, so no picture shows a neighbour.

#[cfg(not(target_arch = "wasm32"))]
mod alone;
pub(crate) mod cameras;
pub(crate) mod develop;
pub(crate) mod floats;
#[cfg(not(target_arch = "wasm32"))]
mod named;
mod photographer;
#[cfg(not(target_arch = "wasm32"))]
mod shapes;
#[cfg(not(target_arch = "wasm32"))]
mod vector;

use egui::{Id, LayerId, Rect, ViewportId};
use futures_channel::oneshot;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use sw_across::{Across, WindowId, time};
use sw_api::sw_api_types::{SessionId, TileNumber, TrackId};
use sw_api::sw_picture_api::PictureError;
use sw_commands::{AreaPictures, CameraLeave, Commands, Develop, DevelopSvg, Framed, Photographer, TileSeen, Wanted};
use sw_timeline_ui::{Look, Looked, look_at, looked};
use ve_picture::{Outline, Shot, Ticket};
use ww_si::{Millis, Percent};

use crate::scene::{self, Shown, Tile};
use cameras::Cameras;
use develop::{Closed, Cut, develop, develop_area};
use photographer::{AppPhotographer, order};

/// Most asks waiting for a frame.
const ASKS_MAX: usize = 8;

/// How often a picture is taken when what it shows moved between the ask and the pixels.
const TRIES_MAX: u8 = 5;

/// How long an order waits for its window to draw a frame.
const SENT_MAX: Millis<u32> = Millis::new(1_000);

/// A picture on its way from the app's next frames.
type Taken = Result<Develop, PictureError>;

/// The same as an SVG.
type SvgTaken = Result<DevelopSvg, PictureError>;

/// The pictures of an area on their way: the cutting and packing, for a thread that serves no calls.
pub(crate) type DevelopArea = Box<dyn FnOnce() -> Result<AreaPictures, PictureError> + Send>;

/// Those from the app's next frames.
type AreaTaken = Result<DevelopArea, PictureError>;

/// Where a picture goes; a caller gone meanwhile wants none.
enum Answer {
    /// The picture of a command.
    Picture(oneshot::Sender<Taken>),
    /// The same as an SVG.
    Svg(oneshot::Sender<SvgTaken>),
    /// The pictures of an area.
    Area(oneshot::Sender<AreaTaken>),
}

/// A frame with what to cut out of it.
struct Exposed {
    shot: Shot,
    cut: Cut,
    looked: Vec<Looked>,
    title: String,
    scale: Percent<u8>,
    closed: Closed,
    cameras: Cameras,
    /// Whose cameras it may show.
    leave: CameraLeave,
}

impl Answer {
    fn is_canceled(&self) -> bool {
        match self {
            Self::Picture(answer) => answer.is_canceled(),
            Self::Svg(answer) => answer.is_canceled(),
            Self::Area(answer) => answer.is_canceled(),
        }
    }

    /// Says `why` there is no picture. An ask that stopped waiting is told nothing.
    fn refuse(self, why: PictureError) {
        match self {
            Self::Picture(answer) => drop(answer.send(Err(why))),
            Self::Svg(answer) => drop(answer.send(Err(why))),
            Self::Area(answer) => drop(answer.send(Err(why))),
        }
    }
}

impl Here<'_> {
    /// Hands over to `answer` the work on `exposed`, seen by `look`, or why there is none.
    fn hand_over(&self, answer: Answer, (exposed, look): (Result<Exposed, PictureError>, Id), sent: &Order) {
        let of = match exposed {
            Ok(of) => of,
            Err(why) => return answer.refuse(why),
        };
        match answer {
            Answer::Picture(answer) => {
                let hidden = of.cameras.hidden_from(of.leave);
                let work = move || develop(&of.shot, &of.cut, of.looked, (of.title, of.scale), &hidden);
                let _unheard = answer.send(Ok(Box::new(work) as Develop));
            }
            #[cfg(not(target_arch = "wasm32"))]
            Answer::Svg(answer) => {
                let view = match sent {
                    Order::Of(wanted) => Some(&wanted.view),
                    Order::Lasso(_) => None,
                };
                vector::begin(self.ctx, (of, look), (view, self.scene.named_tiles(self.ctx)), answer);
            }
            #[cfg(target_arch = "wasm32")]
            Answer::Svg(answer) => {
                let _unused = (look, sent);
                let _unheard = answer.send(Err(PictureError::NotDrawn));
            }
            Answer::Area(answer) => {
                let work = move || develop_area(&of.shot, &of.cut, of.looked, (of.title, of.scale), (of.closed, &of.cameras));
                let _unheard = answer.send(Ok(Box::new(work) as DevelopArea));
            }
        }
    }
}

/// What the app and its photographer share.
#[derive(Default)]
struct Shared {
    /// The asks for the open tiles, until the next frame answers them.
    listed: Vec<oneshot::Sender<Option<Vec<TileSeen>>>>,
    /// The pictures asked for, until the next frame takes them.
    wanted: Vec<(Order, Answer)>,
}

/// What a picture is asked of.
pub(crate) enum Order {
    /// What the session wants.
    Of(Wanted),
    /// What the person drew a lasso around.
    Lasso(Lasso),
}

/// What the person drew.
pub struct Lasso {
    /// The window it was drawn in.
    pub window: WindowId,
    pub outline: Outline,
}

/// Where an order's picture is to be cut out.
pub(crate) struct Aim {
    pub(crate) window: WindowId,
    /// The window in its context.
    pub(crate) viewport: ViewportId,
    pub(crate) cut: Cut,
    /// The lane of the tile it narrows to.
    pub(crate) lane: Option<(SessionId, TrackId)>,
    pub(crate) title: String,
    pub(crate) scale: Percent<u8>,
    /// The tiles on it that some agent of its project does not see.
    pub(crate) closed: Closed,
    /// The Camera views, the previews and the timelines on it.
    pub(crate) cameras: Cameras,
}

/// An order for the window that shows what it is of.
struct Sent {
    window: WindowId,
    order: Order,
    answer: Answer,
    /// How often its window took it, with this time.
    tries: u8,
    /// When the app sent it, by the clock of all windows.
    at: f64,
}

/// The orders sent to the windows, until each takes its own at the start of its frame.
#[derive(Default)]
struct Post(Vec<Sent>);

/// The orders a window gave back, as what they are of moved to another one.
#[derive(Default)]
struct Returned(Vec<(Order, Answer, u8)>);

/// A picture whose pixels are on their way.
struct Taking {
    sent: Sent,
    aim: Aim,
    ticket: Ticket,
    look: Id,
}

/// The app's side: it answers what was asked since the last frame, or sends it to the window that shows it.
pub struct Pictures {
    shared: Arc<Mutex<Shared>>,
    /// Those of a view no window shows.
    #[cfg(not(target_arch = "wasm32"))]
    alone: alone::Alone,
    /// The GPU of the main window, which draws them.
    #[cfg(not(target_arch = "wasm32"))]
    state: Option<egui_wgpu::RenderState>,
}

impl Pictures {
    /// The app's side, and the photographer to give the session's commands, which wakes the main window `ctx` at each
    /// ask; `state` is the GPU of that window.
    pub fn new(ctx: &egui::Context, state: Option<egui_wgpu::RenderState>) -> (Self, Arc<dyn Photographer>) {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let photographer = AppPhotographer { shared: Arc::downgrade(&shared), ctx: ctx.clone() };
        #[cfg(target_arch = "wasm32")]
        let _unused = state;
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(state) = &state {
            vector::note(ctx, state);
        }
        let own = Self {
            shared,
            #[cfg(not(target_arch = "wasm32"))]
            alone: alone::Alone::default(),
            #[cfg(not(target_arch = "wasm32"))]
            state,
        };
        (own, Arc::new(photographer))
    }

    /// The pictures of what `outline`, drawn in `window`, goes around, from the frames to come.
    pub fn lasso(&self, ctx: &egui::Context, lasso: Lasso) -> oneshot::Receiver<AreaTaken> {
        let (answer, answered) = oneshot::channel();
        order(&self.shared, ctx, (Order::Lasso(lasso), Answer::Area(answer)));
        answered
    }

    /// Answers the asks since the last frame from the windows as last drawn, and sends each picture asked for to the window
    /// it is of.
    ///
    /// Those of a view no window shows are drawn here, read through `commands`. `ctx` is the main window's.
    pub fn frame(&mut self, ctx: &egui::Context, commands: &Commands) {
        let Some(asked) = self.shared.lock().ok().map(|mut shared| std::mem::take(&mut *shared)) else {
            return;
        };
        let wanted = self.set_apart(asked.wanted);
        #[cfg(not(target_arch = "wasm32"))]
        self.alone.frame(ctx, self.state.as_ref(), commands);
        #[cfg(target_arch = "wasm32")]
        let _unused = commands;
        let across = Across::of(ctx);
        let returned = across.show(ctx, |Returned(back)| std::mem::take(back));
        Self::give_up_late(ctx);
        if asked.listed.is_empty() && wanted.is_empty() && returned.is_empty() {
            return;
        }
        let windows = scene::windows(ctx);
        for answer in asked.listed {
            let tiles = windows.iter().flat_map(|window| &window.tiles).map(|tile| tile.seen.clone());
            // an ask that stopped waiting dropped its receiver: there is no one to tell
            let _unheard = answer.send(Some(tiles.collect()));
        }
        let scene = Scene { windows: &windows };
        for (order, answer, tries) in wanted.into_iter().map(|(order, answer)| (order, answer, 1)).chain(returned) {
            if answer.is_canceled() {
                continue;
            }
            match scene.aim(&order) {
                Ok(Aim { window, .. }) => {
                    let at = time(ctx);
                    across.with(|Post(post)| post.push(Sent { window, order, answer, tries, at }));
                    across.wake_window(window);
                    ctx.request_repaint_after(Duration::from(SENT_MAX));
                }
                Err(why) => answer.refuse(why),
            }
        }
    }

    /// Takes the pictures of a view no window shows out of `wanted`; what is left is on screen.
    #[cfg(not(target_arch = "wasm32"))]
    fn set_apart(&mut self, wanted: Vec<(Order, Answer)>) -> Vec<(Order, Answer)> {
        let mut shown = Vec::new();
        for (order, answer) in wanted {
            match order {
                Order::Of(wanted) if matches!(wanted.view, Framed::Lane(_) | Framed::Timeline(_) | Framed::Xy(_) | Framed::Robot(_)) => {
                    self.alone.add(wanted, answer);
                }
                on_screen => shown.push((on_screen, answer)),
            }
        }
        shown
    }

    /// The web build draws no view off screen: each is answered with that ([Scene::aim]).
    #[cfg(target_arch = "wasm32")]
    fn set_apart(&mut self, wanted: Vec<(Order, Answer)>) -> Vec<(Order, Answer)> {
        wanted
    }

    /// Answers the orders no window took: a window on a hidden workspace draws no frame.
    fn give_up_late(ctx: &egui::Context) {
        let over = time(ctx) - Duration::from(SENT_MAX).as_secs_f64();
        let late: Vec<Sent> = Across::of(ctx).with(|Post(post)| post.extract_if(.., |sent| sent.at <= over).collect());
        for sent in late {
            sent.answer.refuse(PictureError::Hidden);
        }
    }
}

/// Takes the pictures sent to the window `ctx` draws, and hands over those whose pixels came. Called at the start of each
/// window's frame, before its timelines tell what they show.
pub fn take(ctx: &egui::Context) {
    #[cfg(not(target_arch = "wasm32"))]
    vector::go_on(ctx);
    let own = WindowId::of(ctx);
    let across = Across::of(ctx);
    let sent: Vec<Sent> = across.with(|Post(post)| post.extract_if(.., |sent| sent.window == own).collect());
    let key = Id::unique(("sw.pictures.taking", ctx.viewport_id()));
    let taking: Arc<Mutex<Vec<Taking>>> = ctx.data_mut(|data| data.get_temp_mut_or_default::<Arc<Mutex<Vec<Taking>>>>(key).clone());
    let Ok(mut taking) = taking.lock() else { return };
    if sent.is_empty() && taking.is_empty() {
        return;
    }
    let windows: Vec<Shown> = scene::own(ctx).into_iter().collect();
    let scene = Here { ctx, scene: Scene { windows: &windows } };
    let waiting = std::mem::take(&mut *taking);
    taking.extend(waiting.into_iter().filter_map(|taking| scene.go_on(taking)));
    taking.extend(sent.into_iter().filter_map(|sent| scene.start(sent)));
    if !taking.is_empty() {
        sw_panels::pictured::tell(ctx);
    }
}

/// The window that takes a picture, as its frame begins.
struct Here<'a> {
    ctx: &'a egui::Context,
    scene: Scene<'a>,
}

impl Here<'_> {
    /// Asks for the pixels of `sent`; `None` once it is answered with why there are none, or is another window's.
    fn start(&self, sent: Sent) -> Option<Taking> {
        if sent.answer.is_canceled() {
            return None;
        }
        let aim = match self.scene.aim(&sent.order) {
            Ok(aim) => aim,
            Err(_) if sent.tries < TRIES_MAX => {
                // it was here as the app looked: the app looks again
                let Sent { order, answer, tries, .. } = sent;
                Across::of(self.ctx).change(|Returned(back)| back.push((order, answer, tries + 1)));
                return None;
            }
            Err(why) => {
                sent.answer.refuse(why);
                return None;
            }
        };
        let ticket = match ve_picture::take(self.ctx, aim.viewport) {
            Ok(ticket) => ticket,
            Err(why) => {
                sent.answer.refuse(develop::why(why));
                return None;
            }
        };
        let look = Id::unique(("sw.picture", ticket));
        look_at(self.ctx, look, aim.look());
        #[cfg(not(target_arch = "wasm32"))]
        if matches!(sent.answer, Answer::Svg(_)) {
            shapes::keep(self.ctx, look, (aim.viewport, aim.layer()));
        }
        Some(Taking { sent, aim, ticket, look })
    }

    /// Hands over `taking` once its pixels came; `None` when that is done.
    fn go_on(&self, taking: Taking) -> Option<Taking> {
        let Some(shot) = ve_picture::answer(self.ctx, taking.ticket) else {
            return Some(self.scene.watched(taking));
        };
        let Taking { sent, aim, look, .. } = taking;
        let seen = looked(self.ctx, look);
        let now = self.scene.aim(&sent.order);
        let leave = match &sent.order {
            Order::Of(wanted) => wanted.cameras,
            // the person drew it: what an agent gets of it is made beside it
            Order::Lasso(_) => CameraLeave::All,
        };
        let exposed = match shot.map_err(develop::why).and_then(|shot| Ok((shot, now?))) {
            // between the ask and the pixels it stood still: they show it and nothing else
            Ok((shot, now)) if aim.stayed(&now) => {
                aim.narrowed(&seen).map(|(cut, title)| Exposed {
                    shot,
                    cut,
                    // as of the closed ones, where they were at the ask and where they are now
                    cameras: aim.cameras.and(now.cameras).told(&seen),
                    leave,
                    looked: seen,
                    title,
                    scale: aim.scale,
                    // where they were at the ask and where they are now: the pixels are of a frame between
                    closed: aim.closed.and(now.closed),
                })
            }
            Ok(_) if sent.tries < TRIES_MAX => {
                self.forget_shapes(look);
                return self.start(Sent { tries: sent.tries + 1, ..sent });
            }
            Ok(_) => Err(PictureError::Late),
            Err(why) => Err(why),
        };
        let Sent { order, answer, .. } = sent;
        self.hand_over(answer, (exposed, look), &order);
        // an SVG took them; where none came of it they go too
        self.forget_shapes(look);
        None
    }

    /// Keeps the shapes for `look` no longer.
    fn forget_shapes(&self, look: Id) {
        #[cfg(not(target_arch = "wasm32"))]
        drop(shapes::taken(self.ctx, look));
        #[cfg(target_arch = "wasm32")]
        let _unused = (self, look);
    }
}

/// The windows a picture is looked for in.
pub(crate) struct Scene<'a> {
    pub(crate) windows: &'a [Shown],
}

impl Scene<'_> {
    /// `taking` with the previews of cameras that its window drew last, as its pixels may be of that pass.
    fn watched(&self, mut taking: Taking) -> Taking {
        let aim = &mut taking.aim;
        let layer = aim.layer();
        if let Some(shown) = self.windows.iter().find(|shown| shown.id == aim.window) {
            aim.cameras.see_previews(shown, layer);
        }
        taking
    }

    /// Where `order` is now, when the one who asks may see it.
    pub(crate) fn aim(&self, order: &Order) -> Result<Aim, PictureError> {
        match order {
            Order::Lasso(Lasso { window, outline }) => {
                let shown = self.windows.iter().find(|shown| shown.id == *window);
                let under = shown.and_then(|shown| shown.under(outline));
                Ok(Aim {
                    window: *window,
                    viewport: outline.window,
                    cut: Cut::Lasso(outline.clone()),
                    lane: None,
                    title: under.map_or("Window", |tile| &tile.seen.title).to_owned(),
                    scale: Percent::new(100),
                    closed: shown.map(|shown| Closed::on(shown, outline)).unwrap_or_default(),
                    cameras: shown.map(|shown| Cameras::on(shown, None)).unwrap_or_default(),
                })
            }
            Order::Of(wanted) => match &wanted.view {
                Framed::Window => self.window(wanted),
                Framed::Tile { tile, title } => self.tile(wanted, (*tile, title.as_deref())),
                Framed::Track(track) => self.lane(wanted, *track),
                Framed::Lane(_) | Framed::Timeline(_) | Framed::Xy(_) | Framed::Robot(_) => Err(PictureError::NotDrawn),
            },
        }
    }

    /// The window that shows the project of `wanted`: one of its own, else the main one.
    fn window(&self, wanted: &Wanted) -> Result<Aim, PictureError> {
        let own = self.windows.iter().find(|shown| !shown.is_main && shown.session == Some(wanted.session));
        let shown = own.or_else(|| self.windows.iter().find(|shown| shown.is_main)).ok_or(PictureError::Hidden)?;
        Ok(Aim {
            window: shown.id,
            viewport: shown.viewport,
            cut: Cut::Window,
            lane: None,
            title: "Window".to_owned(),
            scale: wanted.scale,
            closed: Closed::default(),
            cameras: Cameras::on(shown, None),
        })
    }

    /// The tiles of the window `ctx`, each by its title where it is, in points of the window.
    #[cfg(not(target_arch = "wasm32"))]
    fn named_tiles(&self, ctx: &egui::Context) -> Vec<sw_export_ui::Named> {
        let here = self.tiles().map(|(_, tile)| tile);
        let named = here.filter_map(|tile| {
            let place = tile.place.filter(|place| place.window == ctx.viewport_id())?;
            Some(sw_export_ui::Named::new(sw_export_ui::NamedKind::Tile, tile.seen.title.as_str(), place.rect))
        });
        named.collect()
    }

    /// The tiles of the windows, each with its window.
    fn tiles(&self) -> impl Iterator<Item = (&Shown, &Tile)> {
        self.windows.iter().flat_map(|shown| shown.tiles.iter().map(move |tile| (shown, tile)))
    }

    /// The tile `number`; with `title`, only while it is headed so.
    fn tile(&self, wanted: &Wanted, (number, title): (TileNumber, Option<&str>)) -> Result<Aim, PictureError> {
        let mut tiles = self.tiles();
        let (shown, tile) = tiles.find(|(_, tile)| tile.seen.tile == number).ok_or(PictureError::UnknownTile)?;
        if title.is_some_and(|title| title != tile.seen.short_title()) {
            return Err(PictureError::WrongTitle);
        }
        aim_at(shown, tile, wanted)
    }

    /// The timeline of the project of `wanted` on screen, whose lane `track` is looked for in what it shows.
    fn lane(&self, wanted: &Wanted, track: TrackId) -> Result<Aim, PictureError> {
        let is_its = |tile: &Tile| tile.is_timeline && tile.seen.project == Some(wanted.session) && tile.place.is_some();
        let (shown, tile) = self.tiles().find(|(_, tile)| is_its(tile)).ok_or(PictureError::LaneNotShown)?;
        Ok(Aim {
            lane: Some((wanted.session, track)),
            ..aim_at(shown, tile, wanted)?
        })
    }
}

/// Where `tile` of the window `shown` is, when the viewer of `wanted` may see it.
fn aim_at(shown: &Shown, tile: &Tile, wanted: &Wanted) -> Result<Aim, PictureError> {
    if !wanted.viewer.sees(&tile.seen) {
        return Err(PictureError::Private);
    }
    let place = tile.place.ok_or(PictureError::Hidden)?;
    Ok(Aim {
        window: shown.id,
        viewport: place.window,
        cut: Cut::Place(place),
        lane: None,
        title: tile.seen.title.clone(),
        scale: wanted.scale,
        closed: Closed::default(),
        cameras: Cameras::on(shown, Some(place.layer)),
    })
}

impl Aim {
    /// The layer it is on; `None` for what is on any.
    fn layer(&self) -> Option<LayerId> {
        match &self.cut {
            Cut::Place(place) => Some(place.layer),
            Cut::Window | Cut::Lasso(_) => None,
        }
    }

    /// What the timelines tell of it.
    pub(crate) fn look(&self) -> Look {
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
    pub(crate) fn stayed(&self, now: &Self) -> bool {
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
