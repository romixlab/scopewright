//! What an OS window of a project runs (PLAT-8), on a thread and in an egui context of its own where the system lets it
//! (vhrd_egui PLT-25): a second shell with the pages and panels, over a connection of its own. The app's side is
//! [`crate::project_window`].

use eframe::egui;
use egui::{TextureHandle, ViewportCommand, ViewportId};
use std::sync::mpsc::{Receiver, SyncSender};
use sw_across::{Joined, WindowId};
use sw_api::sw_api_types::SessionId;
use sw_session_ui::{Dialogs, ProjectTabs};
use ve_app::Shell;
use ve_basics::RepaintOwner;
use ve_native::{WindowApp, WindowCx, WindowFrame};

use crate::edit::Waits;
use crate::look::Follows;
use crate::pages::Page;
use crate::project_window::{Host, Linked, Order, Placed, Told, title};
use crate::settings;
use crate::window::{Asked, Window};
use sw_scene_ui::scene::{self, Teller};

/// What the app gives a window it opens.
pub(crate) struct Parts {
    /// What the app's windows are made from.
    pub(crate) host: Host,
    /// What names the window.
    pub(crate) key: String,
    /// The window's connection, which leaves with it.
    pub(crate) connection: sw_commands::Window,
    /// How the window asks for files.
    pub(crate) dialogs: Dialogs,
    /// What the app and the window know of each other.
    pub(crate) link: Linked,
    /// What the app has the window do.
    pub(crate) orders: Receiver<Order>,
    /// What the person asks of the app.
    pub(crate) asks: SyncSender<Asked>,
}

/// The window of a project.
pub(crate) struct ProjectApp {
    /// What runs, until the app lets the window go.
    runs: Option<Box<Runs>>,
    /// The window as another window's code reaches it.
    viewport: ViewportId,
    /// Its place among the windows that share the app's state.
    _joined: Joined,
    /// Last: while it lives, answers wake the window.
    _repaints: RepaintOwner,
}

/// The window's panels, and its ways to the app.
struct Runs {
    window: Window,
    parts: Parts,
    session: SessionId,
    settings: settings::Copy,
    look: Follows,
    title: String,
    /// The window showed its session.
    is_shown: bool,
    /// It asked the app to take the project back.
    is_leaving: bool,
    _logo: Option<TextureHandle>,
}

impl ProjectApp {
    /// The window of `cx` on session `id`, from `parts`.
    pub(crate) fn new(cx: &WindowCx<'_>, parts: Parts, id: SessionId) -> Self {
        let (ctx, host) = (&cx.egui_ctx, &parts.host);
        let joined = host.across.join(ctx);
        ve_theme::copy_look(&host.main, ctx);
        let repaints = RepaintOwner::new(ctx);
        ve_basics::share_hover_links(ctx, &host.main);
        let calls = host.calls.with_wake(im_promise::Wake::egui(ctx));
        let commands = parts.connection.commands().clone();
        let (options, logo) = host.shells.options(ctx, calls.clone());
        let context = sw_panels::context(commands.clone(), calls.clone(), (ctx.clone(), cx.render_state.clone()));
        let shell = Shell::in_window(cx, context, options.persist(false).scope(parts.key.clone()));
        let settings = host.settings.copy();
        let tabs = ProjectTabs::only(commands.caller().promises(calls.clone()), id);
        let window = Window::new(shell, (&commands, &calls), tabs, parts.dialogs.clone(), settings.values());
        let has_own_context = *ctx != host.main;
        let viewport = if has_own_context {
            ViewportId::ROOT
        } else {
            ViewportId::from_hash_of(&parts.key)
        };
        Self {
            runs: Some(Box::new(Runs {
                window,
                parts,
                session: id,
                settings,
                look: Follows::default(),
                title: String::new(),
                is_shown: false,
                is_leaving: false,
                _logo: logo,
            })),
            viewport,
            _joined: joined,
            _repaints: repaints,
        }
    }

    /// What runs; `None` once the app let the window go, whose tiles close then.
    fn runs(&mut self) -> Option<&mut Runs> {
        self.runs.take_if(|runs| runs.parts.link.lock().leaves);
        self.runs.as_deref_mut()
    }
}

impl WindowApp for ProjectApp {
    fn logic(&mut self, ctx: &egui::Context, window: &mut WindowFrame<'_>) {
        let viewport = self.viewport;
        let Some(runs) = self.runs() else { return };
        runs.follow_orders();
        // one that is drawn runs the logic of its tiles as it draws, with its own input
        let is_hidden = if ctx.embed_viewports() {
            is_minimized(ctx)
        } else {
            window.is_hidden(ctx)
        };
        if !is_hidden {
            return;
        }
        ve_app::host::window_frame(runs.window.shell.chrome_mut(), window);
        runs.window.shell.logic(ctx);
        runs.window.close_outlived();
        if runs.take_news(ctx) {
            runs.tell_scene(ctx, viewport, WindowId::at(ctx, viewport));
        }
        runs.tell(None);
    }

    fn ui(&mut self, ui: &mut egui::Ui, window: &mut WindowFrame<'_>) {
        let viewport = self.viewport;
        let ctx = ui.ctx().clone();
        // drawn inside the main window, it sees that window's close, which is the app's
        let is_embedded = ctx.embed_viewports();
        let Some(runs) = self.runs() else { return };
        if is_embedded {
            window.keep_open();
        }
        ve_app::host::window_frame(runs.window.shell.chrome_mut(), window);
        runs.follow_orders();
        let is_closing = ctx.input(|input| input.viewport().close_requested()) && !is_embedded;
        if runs.take_news(&ctx) {
            runs.draw(ui);
            runs.tell_scene(&ctx, viewport, WindowId::of(&ctx));
        }
        if is_closing {
            // the project goes back to a tab of the main window first
            window.keep_open();
            runs.go_back();
        }
        runs.tell(ctx.input(|input| input.viewport().outer_rect));
    }

    fn raw_input(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        if let Some(runs) = &mut self.runs {
            WindowApp::raw_input(&mut runs.window.shell, ctx, input);
        }
    }

    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        visuals.panel_fill.to_normalized_gamma_f32()
    }
}

/// Whether the main window is hidden, and with it one drawn inside it.
fn is_minimized(ctx: &egui::Context) -> bool {
    ctx.input(|input| input.raw.viewports.get(&ViewportId::ROOT).is_some_and(|window| window.visible() == Some(false)))
}

impl Runs {
    /// Does what the app ordered since the last frame.
    fn follow_orders(&mut self) {
        while let Ok(order) = self.parts.orders.try_recv() {
            order(&mut self.window);
        }
        if self.parts.link.lock().wants_back {
            self.go_back();
        }
    }

    /// Takes the answers of the window's panels; whether it shows its session, which its connection joins first.
    fn take_news(&mut self, ctx: &egui::Context) -> bool {
        let opens = self.settings.now().projects.similar_opens;
        self.window.tabs.set_similar_opens(opens);
        let notices = self.window.poll(ctx);
        if !self.window.tabs.joined() {
            self.parts.link.lock().early.extend(notices);
            return false;
        }
        self.window.tell(notices);
        if !std::mem::replace(&mut self.is_shown, true) {
            self.ask(Asked::Shown(self.session));
        }
        true
    }

    /// Draws the window and asks the app for what the person did there.
    fn draw(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.look.frame(&ctx);
        crate::areas::follow_drawing(&ctx);
        sw_scene_ui::pictures::take(&ctx);
        sw_scene_ui::videos::follow(&ctx);
        crate::puck::frame(&ctx);
        self.name(&ctx);
        let asks = self.parts.link.lock().quit_asks;
        if let Some(id) = asks.filter(|_| !self.window.keeper.answering()) {
            self.window.keeper.ask_before_quit(id);
        }
        let waits = self.parts.host.across.show(&ctx, |waits: &mut Waits| *waits);
        let (_, asked) = self.window.frame(ui, &self.settings, waits);
        crate::areas::over(&ctx);
        sw_scene_ui::videos::shown::over(&ctx, self.parts.connection.commands());
        for asked in asked {
            match asked {
                Asked::Back => self.go_back(),
                asked => self.ask(asked),
            }
        }
    }

    /// Keeps the window's title that of its project.
    fn name(&mut self, ctx: &egui::Context) {
        let title = title(self.window.tabs.name_of(self.session));
        if self.title != title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }

    /// Asks the app for `asked`. An app that is gone or has more than it can follow is not waited for.
    fn ask(&self, asked: Asked) {
        if self.parts.asks.try_send(asked).is_err() {
            logweaver_marks::warn!("the app did not take what a project window asked");
        }
        self.wake_app();
    }

    /// Asks the app, once, to take the project back into its main window with its tiles. The window goes when the app has
    /// them, so no program of a tile is left without one.
    fn go_back(&mut self) {
        if std::mem::replace(&mut self.is_leaving, true) {
            return;
        }
        let (desk, agents) = (self.window.tabs_of(self.session), self.window.lift_agents());
        let mut link = self.parts.link.lock();
        (link.desk, link.agents) = (desk, agents);
        drop(link);
        self.ask(Asked::Back);
    }

    /// Tells the app of the window at the end of its frame; `rect` is where it is, where the system says.
    fn tell(&mut self, rect: Option<Placed>) {
        let agents = if self.window.tabs.ended() {
            self.window.lift_agents()
        } else {
            None
        };
        let (tabs, keeper) = (&self.window.tabs, &mut self.window.keeper);
        let mut told = Told {
            joined: tabs.joined(),
            ended: tabs.ended(),
            path: tabs.path_of(self.session).map(str::to_owned),
            answering: keeper.answering(),
            saves: keeper.saves(),
        };
        let answer = keeper.take_quit_answer();
        let mut link = self.parts.link.lock();
        // before the first read the app's own word stands, so a layout saved meanwhile keeps the window
        told.path = told.path.or_else(|| link.told.path.clone());
        let is_news = link.told != told || answer.is_some() || link.has_desk || !link.hunts.is_empty();
        link.told = told;
        link.agents = agents.or_else(|| link.agents.take());
        link.rect = rect.or(link.rect);
        if answer.is_some() {
            link.answer = answer;
            link.quit_asks = None;
        }
        drop(link);
        if is_news {
            self.wake_app();
        }
    }

    /// Tells the other windows what this one shows, and the commands what they asked it to.
    fn tell_scene(&mut self, ctx: &egui::Context, viewport: ViewportId, id: WindowId) {
        let drawn = self.window.take_drawn();
        let teller = Teller {
            drawn,
            id,
            viewport,
            session: Some(self.session),
            is_main: false,
            commands: self.parts.connection.commands(),
        };
        scene::tell(ctx, teller, (&self.window.shell, self.window.page().key(), &Page::keys()));
        self.window.tiler.answer(ctx);
    }

    fn wake_app(&self) {
        self.parts.host.across.wake_window(self.parts.host.id);
    }
}
