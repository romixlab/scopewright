//! The arrangements of the tiles the session's commands ask for (PLAT-9, AI-28): a command asks on a task of its own, the app
//! hands the desk to the window that has it at its next frame, and that one answers once it shows the tiles so.

use eframe::egui;
use egui::Context;
use futures_channel::oneshot;
use std::sync::{Arc, Mutex, Weak};
use sw_api::sw_layouts_api::{Layouts as _, Tiles as _, TilesError};
use sw_commands::{Commands, DeskKey, Order};
use sw_layouts::tiles::Tiles;
use sw_panels::{Api, Failed, Started};
use sw_session_ui::Notice;
use ve_app::Grid;
use ve_basics::calls::im_promise::Spec;
use ve_theme::Tone;
use wire_weaver::call::BoxFuture;
use ww_si::Count;
use ww_si::units::Frame;

use crate::window::Window;
use sw_scene_ui::scene;

/// Most arrangements waiting for a frame.
const ORDERS_MAX: usize = 16;

/// How many frames a window waits for the windows of its tiles to show an arrangement, before it answers without them.
const FRAMES_MAX: Count<Frame, u8> = Count::new(60);

/// The action of the notice's button, which takes the arrangement back.
pub(crate) const UNDO: &str = "sw.tiles.undo";

/// Where the answer goes; a command that gave up wants none.
type Answer = oneshot::Sender<Result<(), TilesError>>;

type Shared = Mutex<Vec<(Order, Answer)>>;

/// The app's side: the arrangements asked for since the last frame.
pub(crate) struct Orders {
    shared: Arc<Shared>,
}

impl Orders {
    /// The app's side; `commands` ask it from now on, and each ask wakes `ctx`.
    pub(crate) fn new(ctx: &Context, commands: &Commands) -> Self {
        let shared = Arc::new(Shared::default());
        let tiler = AppTiler { shared: Arc::downgrade(&shared), ctx: ctx.clone() };
        commands.use_tiler(Arc::new(tiler));
        Self { shared }
    }

    /// The arrangements asked for since the last call, each with its tiles as a shell takes them.
    pub(crate) fn take(&self, ctx: &Context) -> Vec<Arranged> {
        let orders = self.shared.lock().map(|mut orders| std::mem::take(&mut *orders)).unwrap_or_default();
        let with_grids = |(order, answer)| Arranged { grids: scene::grids(ctx, &order), order, answer };
        orders.into_iter().map(with_grids).collect()
    }
}

/// The session's side.
struct AppTiler {
    shared: Weak<Shared>,
    ctx: Context,
}

impl sw_commands::Tiler for AppTiler {
    fn arrange(&self, order: Order) -> BoxFuture<'static, Result<(), TilesError>> {
        let (answer, answered) = oneshot::channel();
        if let Some(shared) = self.shared.upgrade()
            && let Ok(mut orders) = shared.lock()
            && orders.len() < ORDERS_MAX
        {
            orders.push((order, answer));
        }
        self.ctx.request_repaint();
        // dropped unanswered: the app is gone or has too many
        Box::pin(async move { answered.await.unwrap_or(Err(TilesError::Late)) })
    }
}

/// An arrangement on its way to the window that has its desk.
pub(crate) struct Arranged {
    pub(crate) order: Order,
    grids: Vec<Grid>,
    answer: Answer,
}

/// An arrangement the window was given, until it shows it.
struct Showing {
    desk: DeskKey,
    tiles: Tiles,
    answer: Answer,
    /// The frames it still waits.
    frames: Count<Frame, u8>,
}

/// A window's part: what it was told to show and has not answered, and the undo its notice started.
pub(crate) struct Tiler {
    api: Api,
    showing: Vec<Showing>,
    undoing: Started<()>,
}

impl Tiler {
    /// The part of a window whose panels call through `api`.
    pub(crate) fn new(api: Api) -> Self {
        Self { api, showing: Vec::new(), undoing: Started::new() }
    }

    /// Takes the last arrangement of an agent back; why it did not start.
    pub(crate) fn undo(&mut self) -> Option<Notice> {
        let api = &self.api;
        let started = self.undoing.start(|| {
            api.run(Spec::command("layouts.tiles.undo"), |root, cx| async move {
                root.layouts().tiles().undo(&cx).await.map_err(Failed::from)
            })
        });
        started.err().map(|full| not_undone(&full))
    }

    /// Why the undos that ended since the last call failed.
    pub(crate) fn poll(&mut self) -> Vec<Notice> {
        self.undoing.poll().into_iter().filter_map(Result::err).map(|failed| not_undone(&failed)).collect()
    }

    /// Answers the arrangements the window shows by now. Called once it told its tiles.
    pub(crate) fn answer(&mut self, ctx: &Context) {
        for mut showing in std::mem::take(&mut self.showing) {
            let is_shown = scene::tiles_on(ctx, &showing.desk).is_none_or(|now| now.is_like(&showing.tiles));
            if is_shown || showing.frames == Count::new(0) {
                // a command that gave up dropped its receiver
                let _unheard = showing.answer.send(Ok(()));
                continue;
            }
            showing.frames -= Count::new(1);
            self.showing.push(showing);
            ctx.request_repaint();
        }
    }
}

fn not_undone(why: &dyn core::fmt::Display) -> Notice {
    Notice::new(Tone::Warn, format!("The tiles did not go back: {why}"))
}

impl Window {
    /// Shows a desk as `arranged` says, unless the person has its tiles in hand.
    pub(crate) fn arrange(&mut self, arranged: Arranged) {
        let Arranged { order, grids, answer } = arranged;
        if answer.is_canceled() {
            return;
        }
        let (owner, page) = (order.desk.session.to_string(), order.desk.page.as_str());
        let done = if self.shell.hands(&owner, page).is_holding {
            Err(TilesError::Dragging)
        } else {
            // the shell says why a widget has to stay, which the error says alike
            self.shell.set_grids(&owner, page, grids).map_err(|_stays| TilesError::StaysInWindow)
        };
        if let Err(why) = done {
            let _unheard = answer.send(Err(why));
            return;
        }
        if let Some(name) = &order.notice {
            let notice = Notice::new(Tone::Neutral, format!("{name} arranged the tiles"));
            self.tell([Notice { offer: Some(("Undo", UNDO)), ..notice }]);
        }
        let Order { desk, tiles, .. } = order;
        self.tiler.showing.push(Showing { desk, tiles, answer, frames: FRAMES_MAX });
    }
}
