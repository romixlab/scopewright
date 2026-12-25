//! A project in an OS window of its own (PLAT-8), as the app holds it: the window itself runs on a thread of its own
//! ([`crate::project_app`]), over a connection of its own bound to the project's session.
//!
//! The app sends it [Order]s, each run on the window's thread, and reads what it last [told](Told) of itself. What the
//! person asks of the app there comes as [Asked] over a channel, and the app's frame is woken for it.

use eframe::egui;
use serde_json::Value;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use sw_across::{Across, WindowId};
use sw_api::sw_api_types::SessionId;
use sw_commands::Commands;
use sw_session_ui::{Dialogs, Notice, ProjectTabs, QuitAnswer};
use ve_native::{WindowCx, WindowHandle, WindowKey, Windows};

use crate::agent_tiles::Lifted;
use crate::app::Hunt;
use crate::names::DISPLAY_NAME;
use crate::project_app::{Parts, ProjectApp};
use crate::settings::Shared;
use crate::shells::Shells;
use crate::window::{Asked, Window};

/// Where a project window opens: its outer rect on the desktop, in points.
pub(crate) type Placed = egui::Rect;

/// A project window as a layout keeps it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Kept {
    /// The project's saved path.
    pub(crate) project: String,
    /// Where the window was.
    pub(crate) rect: Option<Placed>,
}

/// What the app has a window do, on the window's own thread.
pub(crate) type Order = Box<dyn FnOnce(&mut Window) + Send>;

/// Most orders a window has not run yet: a hidden one runs them ten times a second.
const ORDERS_MAX: usize = 256;

/// Most asks of a window the app has not followed yet.
const ASKS_MAX: usize = 64;

/// The share of the main window's size a new project window takes, and how far it lies from the main window's corner.
const BESIDE_SHARE: f32 = 0.8;

/// Where a project window opens when nothing says: over the lower right of the main window, a bit smaller, so both
/// stay in reach.
fn beside(ctx: &egui::Context) -> Placed {
    let main = ctx.input(|input| input.viewport().outer_rect).unwrap_or_else(|| ctx.content_rect());
    Placed::from_min_size(main.min + main.size() * (1.0 - BESIDE_SHARE), main.size() * BESIDE_SHARE)
}

/// What a window told of itself at the end of its last frame.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Told {
    /// Its connection joined the session.
    pub(crate) joined: bool,
    /// Its session closed.
    pub(crate) ended: bool,
    /// The saved path of its project; `None` for one never saved.
    pub(crate) path: Option<String>,
    /// An answer about its unsaved changes is on its way.
    pub(crate) answering: bool,
    /// The session it saves for a quit.
    pub(crate) saves: Option<SessionId>,
}

/// What the app and one of its windows know of each other, beside the orders and the asks.
#[derive(Default)]
pub(crate) struct Link {
    /// What the window told.
    pub(crate) told: Told,
    /// Where the window was last, as the system said.
    pub(crate) rect: Option<Placed>,
    /// The notices of a window that never showed, such as why its project did not open.
    pub(crate) early: Vec<Notice>,
    /// What the person answered about the unsaved changes as the app quits.
    pub(crate) answer: Option<QuitAnswer>,
    /// The project's tiles as they were when the window asked to go back.
    pub(crate) desk: Option<Value>,
    /// The agents' tiles of the window as it asked to go back, or its project closed: they go on in the main one.
    pub(crate) agents: Option<Lifted>,
    /// The hunts for a tile that this window ended without one.
    pub(crate) hunts: Vec<Hunt>,
    /// The window laid out the tiles the app sent it: the app's own go.
    pub(crate) has_desk: bool,
    /// The app quits and asks about the unsaved changes of this session.
    pub(crate) quit_asks: Option<SessionId>,
    /// The app wants the project back in its main window.
    pub(crate) wants_back: bool,
    /// The window is to go, without another ask.
    pub(crate) leaves: bool,
}

/// What a window told and asked since the app last looked.
pub(crate) struct News {
    /// What the person asked of the app there.
    pub(crate) asked: Vec<Asked>,
    /// Its project closed.
    pub(crate) ended: bool,
    /// Of one that ended, the notices it never showed.
    pub(crate) early: Vec<Notice>,
    /// The hunts for a tile it ended without one.
    pub(crate) hunts: Vec<Hunt>,
    /// It laid out the tiles the app sent.
    pub(crate) has_desk: bool,
}

/// A [Link] both sides hold.
#[derive(Clone, Default)]
pub(crate) struct Linked(Arc<Mutex<Link>>);

impl Linked {
    /// It, for as short as a read or a change takes.
    pub(crate) fn lock(&self) -> MutexGuard<'_, Link> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What the app's windows are made from.
#[derive(Clone)]
pub(crate) struct Host {
    /// Opens the OS windows.
    pub(crate) windows: Windows,
    /// The main window's context, whose look a new window takes.
    pub(crate) main: egui::Context,
    /// The main window, to wake.
    pub(crate) id: WindowId,
    /// What all windows share.
    pub(crate) across: Across,
    /// The runtime the panels' calls run on.
    pub(crate) calls: im_promise::Runtime,
    /// The shells' options.
    pub(crate) shells: Shells,
    /// The settings all windows share.
    pub(crate) settings: Shared,
    /// How many project windows were opened: each has a name no other had, also one still on its way out.
    pub(crate) opened: Arc<AtomicU64>,
}

impl Host {
    /// Over the main window's `cc`: `across` is what all windows share.
    pub(crate) fn new(cc: &WindowCx<'_>, across: Across, (calls, shells): (im_promise::Runtime, Shells), settings: Shared) -> Self {
        let id = WindowId::of(&cc.egui_ctx);
        let (windows, main) = (cc.windows.clone(), cc.egui_ctx.clone());
        Self {
            windows,
            main,
            id,
            across,
            calls,
            shells,
            settings,
            opened: Arc::default(),
        }
    }
}

/// What a project window shows at first: a session open in the process, or a project file it opens.
pub(crate) enum First {
    /// The session.
    Session(SessionId),
    /// The project file's path.
    Project(String),
}

/// A project in an OS window of its own, or on its way there.
pub(crate) struct ProjectWindow {
    session: Option<SessionId>,
    /// The commands of the window's connection.
    commands: Commands,
    handle: WindowHandle,
    /// What names the window.
    key: String,
    at: Placed,
    link: Linked,
    orders: SyncSender<Order>,
    asked: Receiver<Asked>,
    /// The project being opened, and what its window is made from once it is.
    opening: Option<(ProjectTabs, Parts)>,
}

impl ProjectWindow {
    /// A window of `host` over `connection` showing `first`, at `at`, else beside the main window. Its files are asked for
    /// through `dialogs`. A project that is not open gets its window once it is. `name` is that of an open one.
    pub(crate) fn open(
        host: &Host,
        connection: sw_commands::Window,
        first: First,
        dialogs: Dialogs,
        (at, name): (Option<Placed>, Option<&str>),
    ) -> Self {
        let (orders, ordered) = sync_channel(ORDERS_MAX);
        let (asks, asked) = sync_channel(ASKS_MAX);
        let key = format!("project-window-{}", host.opened.fetch_add(1, Ordering::Relaxed));
        let at = at.unwrap_or_else(|| beside(&host.main));
        let commands = connection.commands().clone();
        let link = Linked::default();
        link.lock().rect = Some(at);
        let parts = Parts {
            host: host.clone(),
            key: key.clone(),
            connection,
            dialogs,
            link: link.clone(),
            orders: ordered,
            asks,
        };
        let mut window = Self {
            session: None,
            handle: host.windows.handle(WindowKey::new(&key)),
            commands,
            key,
            at,
            link,
            orders,
            asked,
            opening: None,
        };
        match first {
            First::Session(id) => window.show(parts, (id, name)),
            First::Project(path) => {
                let api = window.commands.caller().promises(host.calls.clone());
                window.opening = Some((ProjectTabs::opening(api, path), parts));
            }
        }
        window
    }

    /// Opens the OS window on session `id`, named `name`.
    fn show(&mut self, parts: Parts, (id, name): (SessionId, Option<&str>)) {
        self.session = Some(id);
        let builder = egui::ViewportBuilder::default()
            .with_title(title(name))
            .with_position(self.at.min)
            .with_inner_size(self.at.size());
        let windows = parts.host.windows.clone();
        self.handle = windows.open(WindowKey::new(&self.key), builder, move |cx| Box::new(ProjectApp::new(cx, parts, id)));
    }

    /// Goes on with the project being opened, in a frame of the main window `ctx`.
    pub(crate) fn follow(&mut self, ctx: &egui::Context) {
        let Some((mut tabs, parts)) = self.opening.take() else { return };
        let notices = tabs.poll(ctx);
        self.link.lock().early.extend(notices);
        self.session = tabs.only_session();
        if let Some(id) = self.session.filter(|_| tabs.joined()) {
            self.show(parts, (id, tabs.name_of(id)));
        } else {
            self.link.lock().told.ended = tabs.ended();
            self.opening = Some((tabs, parts));
        }
    }

    /// The session the window shows.
    pub(crate) fn session(&self) -> Option<SessionId> {
        self.session
    }

    /// The commands of its connection.
    pub(crate) fn commands(&self) -> &Commands {
        &self.commands
    }

    /// Whether the window shows session `id`, or opened its project and reads it now.
    pub(crate) fn shows(&self, id: SessionId) -> bool {
        // Until its caller joined the session it was made for, the window is bound to another.
        let bound = self.session.is_none() || self.link.lock().told.joined;
        self.session == Some(id) || (bound && self.commands.focused() == id)
    }

    /// Has the window do `order` in its next frame; whether it has room for it.
    pub(crate) fn order(&self, order: impl FnOnce(&mut Window) + Send + 'static) -> bool {
        let is_sent = !matches!(self.orders.try_send(Box::new(order)), Err(TrySendError::Full(_)));
        self.handle.wake();
        is_sent
    }

    /// What the window told and asked since the last call.
    pub(crate) fn take_news(&self) -> News {
        let asked = self.asked.try_iter().take(ASKS_MAX).collect();
        let mut link = self.link.lock();
        let ended = link.told.ended;
        News {
            asked,
            ended,
            early: if ended { std::mem::take(&mut link.early) } else { Vec::new() },
            hunts: std::mem::take(&mut link.hunts),
            has_desk: std::mem::take(&mut link.has_desk),
        }
    }

    /// Whether the OS window is gone without a word, such as one the system had no graphics for.
    pub(crate) fn is_lost(&self) -> bool {
        self.opening.is_none() && !self.handle.is_open()
    }

    /// What the window and the app know of each other. Never keep it over another call.
    pub(crate) fn link(&self) -> MutexGuard<'_, Link> {
        self.link.lock()
    }

    /// The link, for an order to answer into.
    pub(crate) fn linked(&self) -> Linked {
        self.link.clone()
    }

    /// Has the window ask about the unsaved changes of session `asks`, or of none; it asks until it is answered.
    pub(crate) fn ask_before_quit(&self, asks: Option<SessionId>) {
        let mut link = self.link.lock();
        // an answer the app has not read yet stands
        let asks = asks.filter(|_| link.answer.is_none());
        let is_new = link.quit_asks != asks;
        link.quit_asks = asks;
        drop(link);
        if is_new {
            self.handle.wake();
        }
    }

    /// Has the window send its project back to the main one.
    pub(crate) fn send_back(&self) {
        self.link.lock().wants_back = true;
        self.handle.wake();
    }

    /// The window as a layout keeps it; `None` for a project never saved.
    pub(crate) fn kept(&self) -> Option<Kept> {
        let link = self.link.lock();
        Some(Kept { project: link.told.path.clone()?, rect: link.rect })
    }

    /// Brings the window to the front.
    pub(crate) fn raise(&self) {
        self.handle.raise();
    }

    /// What reaches the window from another one's thread.
    pub(crate) fn handle(&self) -> WindowHandle {
        self.handle.clone()
    }

    /// Closes the window.
    pub(crate) fn close(self) {
        self.link.lock().leaves = true;
        self.handle.close();
        self.handle.wake();
    }
}

/// The title of the window of the project named `name`.
pub(crate) fn title(name: Option<&str>) -> String {
    format!("{} - {DISPLAY_NAME}", name.unwrap_or("project"))
}
