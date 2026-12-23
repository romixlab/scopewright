//! A project in an OS window of its own (PLAT-8): a second shell with the pages and panels, drawn inside the
//! main window's frame while it is seen, calling on a connection of its own bound to the project's session.

use eframe::egui;
use eframe::egui_wgpu::RenderState;
use sw_api::sw_api_types::SessionId;
use sw_session_ui::{Dialogs, Notice, ProjectTabs};
use ve_app::{Shell, ShellOptions};

use crate::names::DISPLAY_NAME;
use crate::settings::Layered;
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

/// The share of the main window's size a new project window takes, and how far it lies from the main window's corner.
const BESIDE_SHARE: f32 = 0.8;

/// Where a project window opens when nothing says: over the lower right of the main window, a bit smaller, so both
/// stay in reach.
fn beside(ctx: &egui::Context) -> Placed {
    let main = ctx.input(|input| input.viewport().outer_rect).unwrap_or_else(|| ctx.content_rect());
    Placed::from_min_size(main.min + main.size() * (1.0 - BESIDE_SHARE), main.size() * BESIDE_SHARE)
}

/// A project in an OS window of its own.
pub(crate) struct ProjectWindow {
    window: Window,
    /// The window's connection, which leaves when this drops.
    connection: sw_commands::Window,
    viewport: egui::ViewportId,
    /// Where to open, until the window was drawn once.
    at: Option<Placed>,
    /// Where the window was last, as the system said.
    rect: Option<Placed>,
    /// Whether the window showed its session yet.
    shown: bool,
    /// Whether the last frame drew the window, which runs its tiles' logic too.
    is_drawn: bool,
    /// The notices before the window showed, for the main window when it never does.
    early: Vec<Notice>,
}

/// What a project window shows at first: a session open in the process, or a project file it opens.
pub(crate) enum First {
    /// The session.
    Session(SessionId),
    /// The project file's path.
    Project(String),
}

impl ProjectWindow {
    /// A window over `connection` showing `first`, its shell from `options`, at `at`, else beside the main window. Its widgets
    /// draw through `render_state` and call on `calls`; its files are asked for through `dialogs`.
    pub(crate) fn open(
        ctx: &egui::Context,
        connection: sw_commands::Window,
        first: First,
        (options, render_state, calls): (ShellOptions, Option<RenderState>, im_promise::Runtime),
        dialogs: Dialogs,
        (layered, at): (&Layered, Option<Placed>),
    ) -> Self {
        let at = at.unwrap_or_else(|| beside(ctx));
        let commands = connection.commands().clone();
        let key = format!("project-window-{}", connection.connection().0);
        let cx = sw_panels::context(commands.clone(), calls.clone(), (ctx.clone(), render_state));
        let options = options.persist(false).scope(key.clone());
        let shell = Shell::with_load(ctx, None, cx, options);
        let tabs = match first {
            First::Session(id) => ProjectTabs::only(commands.caller().promises(calls.clone()), id),
            First::Project(path) => ProjectTabs::opening(commands.caller().promises(calls.clone()), path),
        };
        Self {
            window: Window::new(shell, (&commands, &calls), tabs, dialogs, layered),
            connection,
            viewport: egui::ViewportId::from_hash_of(&key),
            at: Some(at),
            rect: Some(at),
            shown: false,
            is_drawn: false,
            early: Vec::new(),
        }
    }

    /// Opens a project similar to an open one as `opens` says.
    pub(crate) fn set_similar_opens(&mut self, opens: sw_settings::SimilarOpens) {
        self.window.tabs.set_similar_opens(opens);
    }

    /// The session the window shows.
    pub(crate) fn session(&self) -> Option<SessionId> {
        self.window.tabs.only_session()
    }

    /// Whether the window shows session `id`, or opened its project and reads it now.
    pub(crate) fn shows(&self, id: SessionId) -> bool {
        // Until its caller joined the session it was made for, the window is bound to another.
        let bound = self.session().is_none() || self.window.tabs.joined();
        self.session() == Some(id) || (bound && self.connection.commands().focused() == id)
    }

    /// Where the window was last, as the system said.
    pub(crate) fn rect(&self) -> Option<Placed> {
        self.rect
    }

    /// The window's panels and its shell, which holds the project's tiles.
    pub(crate) fn window(&self) -> &Window {
        &self.window
    }

    /// The window, to lay out the project's tiles.
    pub(crate) fn window_mut(&mut self) -> &mut Window {
        &mut self.window
    }

    /// The window's shell, to arrange its tiles.
    pub(crate) fn shell_mut(&mut self) -> &mut Shell {
        &mut self.window.shell
    }

    /// The keeping of the window's session, which asks before the app quits.
    pub(crate) fn keeper_mut(&mut self) -> &mut sw_session_ui::Keeper {
        &mut self.window.keeper
    }

    /// Whether the window's session closed.
    pub(crate) fn ended(&self) -> bool {
        self.window.tabs.ended()
    }

    /// The saved path of the window's project; `None` for one never saved.
    pub(crate) fn path(&self) -> Option<&str> {
        self.window.tabs.path_of(self.session()?)
    }

    /// The window as a layout keeps it; `None` for a project never saved.
    pub(crate) fn kept(&self) -> Option<Kept> {
        Some(Kept { project: self.path()?.to_owned(), rect: self.rect })
    }

    /// The notices of a window that never showed, such as why its project did not open.
    pub(crate) fn take_early(&mut self) -> Vec<Notice> {
        std::mem::take(&mut self.early)
    }

    /// The OS window.
    pub(crate) fn viewport(&self) -> egui::ViewportId {
        self.viewport
    }

    /// Brings the window to the front.
    pub(crate) fn raise(&self, ctx: &egui::Context) {
        ctx.send_viewport_cmd_to(self.viewport, egui::ViewportCommand::Focus);
    }

    /// Runs the logic of the window's tiles in a frame that does not draw them: an agent's phase is noted there, and a
    /// quit asks by it (AI-25). `ctx` is the main window's. A window that is drawn runs it itself, with its own input.
    pub(crate) fn logic(&mut self, ctx: &egui::Context) {
        // eframe draws no window at all while it knows the main one to be hidden
        let is_main_hidden = ctx.input(|input| input.viewport().visible() == Some(false));
        if is_main_hidden || !self.is_drawn {
            self.window.shell.logic(ctx);
        }
    }

    /// Takes the window's news and draws it in its viewport, once its connection joined its session; what the
    /// person asked of the app there. A close of the OS window asks [Asked::Back]. A window on a hidden workspace is
    /// not drawn, and nothing is asked there.
    pub(crate) fn show(&mut self, ctx: &egui::Context, layered: &mut Layered, waits: crate::edit::Waits) -> Vec<Asked> {
        let notices = self.window.poll(ctx);
        let (Some(id), true) = (self.session(), self.window.tabs.joined()) else {
            self.early.extend(notices);
            return Vec::new();
        };
        self.window.tell(notices);
        let first = !std::mem::replace(&mut self.shown, true);
        let name = self.window.tabs.name_of(id).unwrap_or("project");
        let mut builder = egui::ViewportBuilder::default().with_title(format!("{name} - {DISPLAY_NAME}"));
        if let Some(at) = self.at.take() {
            builder = builder.with_position(at.min).with_inner_size(at.size());
        }
        let window = &mut self.window;
        // only a frame's first pass sees its clicks and the close, and egui may discard that pass and run another
        let mut asked: Vec<_> = first.then_some(Asked::Shown(id)).into_iter().collect();
        let rect = ve_native::show_window(ctx, self.viewport, builder, |ui, class| {
            let (out, picks) = window.frame(ui, layered, waits);
            asked.extend(picks);
            // drawn inside the main window, it sees that window's close, which is the app's
            if out.closing && class != egui::ViewportClass::EmbeddedWindow {
                asked.push(Asked::Back);
            }
            ui.ctx().input(|input| input.viewport().outer_rect)
        });
        let was_drawn = std::mem::replace(&mut self.is_drawn, rect.is_some());
        if was_drawn && !self.is_drawn {
            ctx.request_repaint(); // this frame ran no logic of the tiles: the next one does
        }
        self.rect = rect.flatten().or(self.rect);
        asked
    }
}
