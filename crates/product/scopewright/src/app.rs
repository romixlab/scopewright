//! The window: vhrd_egui's app shell (`ve_app`) around the four pages, the Sources tree and the inspector.
//!
//! State comes in three kinds (`vhrd_egui` AGENTS.md): *settings* the user configured (persisted),
//! *visual* layout state (persisted: the shell keeps each page's tiles and the panels), *transient* caches and
//! connections (rebuilt at start, never saved).

#[cfg(not(target_arch = "wasm32"))]
mod agents;
mod closed;
mod opened;
mod placing;
mod quit;
mod start;

use eframe::egui;
use eframe::egui_wgpu::RenderState;
use egui::load::SizedTexture;
use egui::{ImageSource, TextureHandle};
use ve_app::{Shell, ShellOptions};
use ve_basics::{BuildInfo, StartupGuard};
use ve_dash::Message;
use ve_theme::Tone;
use ve_theme::panel::Shown;
use ve_theme::topbar::Logo;

use crate::arrange::Arrangements;
use crate::names::DISPLAY_NAME;
use crate::pages::{self, Page, SOURCES_TOOL};
use crate::project_window::{First, Placed, ProjectWindow};
use crate::reach::Reaching;
use crate::session::Session;
use crate::settings::Layered;
use crate::window::{Asked, Window, anchored};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use sw_actors_ui::Waiting;
use sw_api::sw_api_types::SessionId;
use sw_panels::Opener;
use sw_session_ui::{Dialogs, Folders, PickKind, Picker, ProjectTabs};

/// The app's icon, also its mark in the top bar.
const ICON_PNG: &[u8] = include_bytes!("../assets/icon_256.png");

/// The longest one frame writes to the sessions' stores: a page has no thread for it, and a frame drawn at 60 Hz has
/// 16 ms. What stays queued is written in the next frames.
#[cfg(target_arch = "wasm32")]
const STORE_WRITES_MAX: exact_units::Millis<u32> = exact_units::Millis::new(4);

/// What the user configured; persisted between runs through eframe storage (`app.ron`).
#[derive(Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Settings {
    /// The folder File, Open last picked a project from, where its dialog opens (FILE-8).
    pub projects_folder: Option<PathBuf>,
    /// The folder File, Import last picked a sound file from, where its dialog opens (FILE-8).
    pub audio_folder: Option<PathBuf>,
    /// The kept release that ran last, for "Updated to VERSION" after a restart into another (PLAT-48).
    pub last_release: Option<String>,
    /// The key of the main window's desk in front at the last save, which the next start goes on with (PLAT-8).
    pub desk: Option<String>,
}

/// The shell's options for Scopewright: the pages' actions, both side panels from the app, a fresh layout's left one on
/// its rail and its right one hidden; the open-widget menu offers every widget the app links.
pub fn options(build: BuildInfo) -> ShellOptions {
    let options = ShellOptions::new(DISPLAY_NAME, build)
        .description(
            "A protocol analyzer and device bench for WireWeaver devices: buses, signals, power and packets on one \
             timeline.",
        )
        .actions(pages::actions())
        .actions(crate::edit::actions())
        .actions(sw_session_ui::actions())
        .actions(sw_session_ui::open_actions())
        .actions(sw_session_ui::project_actions())
        .slot_panels(true, true)
        .first_tool(SOURCES_TOOL)
        // A fresh layout leaves the timeline the room: the left panel on its rail, the right one hidden.
        .panels_shown(Shown::Rail, Shown::Hidden);
    anchored(options)
}

/// The machine's RAM, which `session.memory_max` takes its share of; unknown where the system does not say.
fn machine_ram() -> Option<sw_settings::Bytes> {
    #[cfg(target_os = "linux")]
    if let Ok(info) = ve_os::status::meminfo() {
        return Some(sw_settings::Bytes::new(info.total_bytes));
    }
    None
}

/// Makes the shell's options again, for each window's shell.
type MakeOptions = Box<dyn Fn() -> ShellOptions>;

/// The eframe app.
pub struct App {
    /// The main window: its shell, a tab per open session, and the panels over the app's own connection.
    main: Window,
    /// Transient: the projects shown in OS windows of their own (PLAT-8).
    windows: Vec<ProjectWindow>,
    /// Transient: the arrangements a layout or a project saves and restores.
    arrangements: Arrangements,
    /// Transient: the projects opened anew and the layouts they kept, until they are laid out.
    opened: Vec<(SessionId, serde_json::Value)>,
    /// The shell's options, for a project window's shell.
    options: MakeOptions,
    /// The wgpu render state a project window's widgets draw through.
    render_state: Option<RenderState>,
    /// Transient: the runtime every window's panels' calls run on (PLAT-53).
    calls: im_promise::Runtime,
    /// How every window asks for files, and where each kind's dialog opens.
    dialogs: Dialogs,
    settings: Settings,
    /// The settings from their files, variables and flags (PLAT-18); the Settings window changes them.
    layered: Layered,
    /// Transient: a new session each start.
    session: Session,
    /// Transient: the calls that wait for the person, for their entry on the bottom bar.
    waiting: Waiting,
    /// Transient: the widgets the layout gains, such as a device's view an agent opened, each opened as a tab.
    opener: Opener,
    /// Transient: the connection of the page's device as the app starts (PLAT-6).
    reaching: Reaching,
    guard: Option<StartupGuard>,
    /// Transient: a close of the main window that asks about the unsaved projects first (PLAT-8).
    quitting: Option<quit::Quitting>,
    /// Transient: a close that asks about the agents that would end with it (AI-25).
    ending: Option<closed::Ending>,
    /// Transient: the system asked the app to stop, such as at a logout, and its projects are closed.
    #[cfg(unix)]
    stopped: crate::stop::Stopped,
    /// Transient: the socket agents connect to, open as long as the window.
    #[cfg(not(target_arch = "wasm32"))]
    agents: Option<sw_serve::McpHost>,
    /// Transient: the folder of the agents' socket and the settings it runs with, once it was taken; a change of
    /// the settings opens it again.
    #[cfg(not(target_arch = "wasm32"))]
    agents_on: Option<(PathBuf, sw_settings::McpSettings)>,
    /// Transient: the bursts settings the session's presets were last made from (TL-15).
    bursts_given: sw_settings::BurstsSettings,
    /// Transient: the session settings the limits were last made from, and the machine's RAM, read at start (PLAT-8).
    session_given: (sw_settings::SessionSettings, Option<sw_settings::Bytes>),
    /// The top bar's mark; the texture lives as long as this handle.
    _logo: Option<TextureHandle>,
}

impl App {
    /// Builds the app from eframe's creation context with [`options`].
    ///
    /// `guard` is the startup crash guard from `main` (`None` in tests). `build` is the binary's build info, which
    /// the top bar's badge shows. `layered` are the settings `main` loaded. `data` is the folder of the logs and of
    /// projects not saved yet; without one they stay in memory.
    ///
    /// # Errors
    ///
    /// When the system starts no thread for the session runtime: no call of the window could run.
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        guard: Option<StartupGuard>,
        build: BuildInfo,
        layered: Layered,
        data: Option<PathBuf>,
    ) -> std::io::Result<Self> {
        Self::with_options(cc, guard, move || options(build.clone()), layered, data)
    }

    /// [`Self::new`] on the shell's `options`, such as [`options`] made the same on every machine for a test; each
    /// window's shell takes them anew.
    ///
    /// # Errors
    ///
    /// When the system starts no thread for the session runtime: no call of the window could run.
    pub fn with_options(
        cc: &eframe::CreationContext<'_>,
        guard: Option<StartupGuard>,
        options: impl Fn() -> ShellOptions + 'static,
        layered: Layered,
        data: Option<PathBuf>,
    ) -> std::io::Result<Self> {
        let limits = sw_commands::Limits::of(&layered.settings().session, machine_ram());
        let calls = crate::session::promise_settings(&layered.settings().calls);
        let (session, calls, no_project) = Session::for_this_user(data, limits, layered.settings().session.threads, calls)?;
        let found = session.find_devices();
        #[cfg(not(target_arch = "wasm32"))]
        let mcp = layered.settings().mcp;
        let app = Self::with_session(cc, guard, options, (session, calls), layered);
        if let Some(error) = no_project {
            app.warn(error);
        }
        if let Err(error) = found {
            app.warn(format!("No device is found: the port to the WireWeaver hub did not start: {error}"));
        }
        #[cfg(not(target_arch = "wasm32"))]
        let app = {
            let mut app = app;
            app.take_agents(mcp, sw_serve::socket_dir());
            app
        };
        // a test's app, made from a session, has no 3D mouse: it would reach the system's spacenavd
        #[cfg(unix)]
        crate::puck::Puck::start_default(&cc.egui_ctx);
        Ok(app)
    }

    /// [`Self::with_options`] over `session`, its panels' calls on `calls`, such as a test's session with a fixed
    /// person and record, its calls settled by hand. Each problem of `layered` is a warning in the bottom bar.
    pub fn with_session(
        cc: &eframe::CreationContext<'_>,
        guard: Option<StartupGuard>,
        options: impl Fn() -> ShellOptions + 'static,
        (session, calls): (Session, im_promise::Runtime),
        layered: Layered,
    ) -> Self {
        // An answer asks for a frame of the window that made the call.
        let calls = calls.with_wake(im_promise::Wake::egui(&cc.egui_ctx));
        let slow_frame = layered.settings().calls.slow_frame.millis().map(Duration::from);
        let (options, logo) = shell_options(&cc.egui_ctx, options, calls.clone(), slow_frame);
        let settings: Settings = cc.storage.and_then(|s| eframe::get_value(s, eframe::APP_KEY)).unwrap_or_default();
        // Every widget takes the session's commands and the render state from the shared context.
        let cx = sw_panels::context(session.commands().clone(), calls.clone(), (cc.egui_ctx.clone(), cc.wgpu_render_state.clone()));
        let shell = Shell::new(cc, cx, options());
        if let Some(moved) = guard.as_ref().and_then(|g| g.recovered.as_ref()) {
            shell.messages().push(Message::new(
                Tone::Warn,
                format!(
                    "The last start failed before the window appeared: the saved state moved to {} and the app \
                     started with defaults",
                    moved.display()
                ),
            ));
        }
        let bursts_given = layered.settings().bursts.clone();
        let session_given = (layered.settings().session, machine_ram());
        let commands = session.commands().clone();
        start::give_settings(&commands, &layered, &shell);
        commands.set_widget_kinds(sw_panels::widget_kinds().map(|known| known.kind.to_owned()));
        #[cfg(not(target_arch = "wasm32"))]
        let picker = Some(Arc::new(sw_session_ui::Dialog) as Arc<dyn Picker>);
        // the page gives its own: [App::use_page]
        #[cfg(target_arch = "wasm32")]
        let picker: Option<Arc<dyn Picker>> = None;
        let (arrangements, arranger) = Arrangements::new(&cc.egui_ctx);
        commands.use_arranger(arranger);
        let tabs = ProjectTabs::new(commands.caller().promises(calls.clone()));
        let dialogs = Dialogs {
            picker,
            folders: Folders::new(settings.projects_folder.clone(), settings.audio_folder.clone()),
        };
        let mut main = Window::new(shell, (&commands, &calls), tabs, dialogs.clone(), &layered)
            .recovering(commands.caller().promises(calls.clone()))
            .telling_takes(commands.caller().promises(calls.clone()));
        main.resume_desk(settings.desk.as_deref());
        // The app starts on an empty session: the demo loop plays on the Timeline page, whichever page was left.
        if layered.settings().start.demo_loop {
            main.show_page(Page::Timeline);
        }
        let now = Arc::new(move || commands.now());
        let waiting = Waiting::new(session.commands().actors().clone(), now, &cc.egui_ctx);
        let opener = Opener::new(session.commands().caller().promises(calls.clone()), session.commands().clone());
        Self {
            main,
            windows: Vec::new(),
            arrangements,
            opened: Vec::new(),
            options,
            render_state: cc.wgpu_render_state.clone(),
            calls,
            dialogs,
            settings,
            layered,
            opener,
            reaching: Reaching::default(),
            session,
            waiting,
            guard,
            quitting: None,
            ending: None,
            #[cfg(unix)]
            stopped: crate::stop::Stopped::default(),
            #[cfg(not(target_arch = "wasm32"))]
            agents: None,
            #[cfg(not(target_arch = "wasm32"))]
            agents_on: None,
            bursts_given,
            session_given,
            _logo: logo,
        }
    }

    /// Takes agents on a socket in `dir` when `settings` turns it on; a socket that does not open is a warning. A
    /// change of the settings later closes it and takes agents again with the new ones.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn take_agents(&mut self, settings: sw_settings::McpSettings, dir: std::io::Result<std::path::PathBuf>) {
        if let Some(old) = self.agents.take() {
            old.close();
        }
        let dir = match dir {
            Ok(dir) => dir,
            Err(error) => return self.warn(format!("Agents cannot connect: {}", sw_serve::HostError::Folder(error))),
        };
        self.agents_on = Some((dir.clone(), settings));
        if !settings.socket {
            return self.tell_tiles();
        }
        let host = self.session.take_agents(settings, &dir);
        match host {
            Ok(host) => self.agents = Some(host),
            Err(error) => self.warn(format!("Agents cannot connect: {error}")),
        }
        self.tell_tiles();
    }

    /// Shows the updates over `source` in the top bar's badge, Restart planning into `relaunch`, and answers the `updates` commands
    /// from it (PLAT-48); a restart closes `ctx`'s window.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn use_updates(&mut self, ctx: &egui::Context, source: Arc<dyn crate::updates::UpdateSource>, relaunch: ve_update::Relaunch) {
        let commands = self.session.commands().clone();
        self.show_updates(ctx, crate::updates::Updates::new(source, self.layered.settings().updates, relaunch, commands));
    }

    /// Shows `updates` in the top bar's badge and answers the `updates` commands from its source (PLAT-48); a restart
    /// closes `ctx`'s window.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn show_updates(&mut self, ctx: &egui::Context, updates: crate::updates::Updates) {
        self.session.commands().use_updater(updates.updater(ctx));
        self.main.updates = Some(updates);
    }

    /// Lists the one device at the WebSocket address `url`, connects it and opens its view: the device a browser page is
    /// about (PLAT-6). Its connections run on `spawn`. One that cannot be connected is a warning, and stays listed.
    /// The start page's demo loop does not play beside it. `told` hears once whether the view is open, or why not.
    pub fn open_device_at(&mut self, ctx: &egui::Context, url: &str, spawn: sw_devices::Spawn, told: impl Fn(Result<(), &str>) + 'static) {
        sw_timeline_ui::end_demo(ctx);
        self.session.reach_device(url, spawn);
        let api = self.session.commands().caller().promises(self.calls.clone());
        if self.reaching.open_first(&api, Box::new(told)).is_err() {
            self.warn(format!("{url} was not connected: another device is being connected"));
        }
    }

    /// Opens the demo, as its button on the start page does.
    pub fn open_demo(&mut self) {
        self.main.tabs.open_demo();
    }

    /// Shows how the browser page draws in the Settings window, with the choice to change it (PLAT-6).
    pub fn show_drawing(ctx: &egui::Context, drawing: crate::Drawing) {
        crate::drawing::show(ctx, drawing);
    }

    /// Shows `text` as a warning in the bottom bar's messages.
    pub fn warn(&self, text: String) {
        self.main.warn(text);
    }

    /// Shows `text` in the bottom bar's messages, not as a warning.
    pub fn tell(&self, text: String) {
        self.main.tell([sw_session_ui::Notice { tone: Tone::Neutral, text }]);
    }

    /// What came since the last frame: the notices of the requests that wait, the main window's panels' answers,
    /// and a tab for each widget the layout gained.
    fn take_news(&mut self, ctx: &egui::Context) {
        for notice in self.waiting.poll(ctx) {
            self.main.shell.messages().push(Message::new(notice.tone, notice.text));
        }
        let notices = self.main.poll(ctx);
        self.main.tell(notices);
        self.main.show_desk();
        for opened in self.opener.poll(ctx) {
            match opened {
                Ok(opened) => self.open_gained(opened),
                Err(error) => self.warn(error),
            }
        }
        for error in self.reaching.failed() {
            self.warn(format!("The device was not opened: {error}"));
        }
        self.reveal_asked();
    }

    /// Opens and saves projects as files of the browser page the app runs in (PLAT-6): `files` reads what the person
    /// picked through `picker` and gives back downloads.
    ///
    /// Returns what says whether a project holds unsaved changes, for the page to ask before it closes.
    pub fn use_page(&mut self, picker: Arc<dyn Picker>, files: Arc<dyn sw_commands::PageFiles>) -> impl Fn() -> bool + use<> {
        let commands = self.session.commands().clone();
        commands.use_page_files(files);
        self.use_picker(picker);
        move || !commands.unfinished().is_empty()
    }

    /// Asks for a file through `picker` in place of the system's dialog, such as a test's answer, in every window.
    pub fn use_picker(&mut self, picker: Arc<dyn Picker>) {
        self.main.files.use_picker(picker.clone());
        self.main.projects.use_picker(picker.clone());
        self.dialogs.picker = Some(picker);
    }

    /// The settings from their layers.
    pub fn settings(&self) -> &Layered {
        &self.layered
    }

    /// Follows a change on the Settings window: a change that was not saved is a warning, and the agents' socket, their
    /// file reach, the bursts lanes' presets and what a save keeps of the analyses take changed settings.
    fn follow_settings(&mut self) {
        for failed in self.layered.take_failed() {
            self.warn(format!("The setting was not saved: {failed}"));
        }
        let (session, machine) = self.session_given;
        if session != self.layered.settings().session {
            self.session_given.0 = self.layered.settings().session;
            self.session.commands().set_limits(sw_commands::Limits::of(&self.session_given.0, machine));
        }
        if self.bursts_given != self.layered.settings().bursts {
            self.bursts_given = self.layered.settings().bursts.clone();
            for problem in self.session.commands().use_bursts_presets(&self.bursts_given) {
                self.warn(format!("Settings: {problem}"));
            }
        }
        self.session.commands().use_session_settings(self.layered.settings().session);
        self.session.commands().use_analysis_settings(self.layered.settings().analysis);
        self.session.commands().use_agents_settings(self.layered.settings().agents());
        start::give_scripts(self.session.commands(), &self.layered);
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(updates) = self.main.updates.as_mut() {
            updates.follow(self.layered.settings().updates);
        }
        let similar_opens = self.layered.settings().projects.similar_opens;
        self.main.tabs.set_similar_opens(similar_opens);
        for window in &mut self.windows {
            window.set_similar_opens(similar_opens);
        }
        #[cfg(not(target_arch = "wasm32"))]
        self.follow_agents();
    }

    /// The window's session: the command API every panel calls.
    pub fn session(&self) -> &Session {
        &self.session
    }

    /// The main window's shell, to read the page shown and the panels.
    pub fn shell(&self) -> &Shell {
        &self.main.shell
    }

    /// The main window's shell, to arrange its tiles.
    pub fn shell_mut(&mut self) -> &mut Shell {
        &mut self.main.shell
    }

    /// The page the main window shows; the first until one is picked.
    pub fn page(&self) -> Page {
        self.main.page()
    }

    /// Show `page` in the main window.
    pub fn show_page(&mut self, page: Page) {
        self.main.show_page(page);
    }

    /// Opens the Settings window at the page `key`, such as `"mcp"` for Agents.
    pub fn open_settings(&mut self, key: &str) {
        self.main.shell.chrome_mut().open_settings(Some(key));
    }

    /// The sessions shown in OS windows of their own, oldest window first.
    pub fn windowed(&self) -> Vec<SessionId> {
        self.windows.iter().filter_map(ProjectWindow::session).collect()
    }

    /// Moves session `id`, a tab of the main window, to an OS window of its own at `at`: the main window focuses
    /// another tab when it showed it. The main window's last tab stays, with a warning.
    pub fn move_out(&mut self, ctx: &egui::Context, id: SessionId, at: Option<Placed>) {
        if let Some(reason) = self.main.tabs.stays(id) {
            return self.warn(format!("The project stays: {reason}"));
        }
        let connection = match self.session.commands().window() {
            Ok(connection) => connection,
            Err(error) => return self.warn(format!("The project stays: {error}")),
        };
        if self.main.tabs.current() == Some(id) && !self.main.tabs.pick_other(id) {
            return self.warn(format!("The project stays: {}", sw_session_ui::KEEPS_ONE));
        }
        self.open_window(ctx, connection, First::Session(id), at);
        self.desk_out(id);
    }

    /// A project window over `connection` showing `first`, at `at`.
    fn open_window(&mut self, ctx: &egui::Context, connection: sw_commands::Window, first: First, at: Option<Placed>) {
        let made = ((self.options)(), self.render_state.clone(), self.calls.clone());
        let window = ProjectWindow::open(ctx, connection, first, made, self.dialogs.clone(), (&self.layered, at));
        self.windows.push(window);
        self.main.tabs.set_elsewhere(self.windowed());
    }

    /// Moves session `id`, shown in an OS window of its own, back to a tab of the main window, which focuses it.
    pub fn move_back(&mut self, id: SessionId) {
        if let Some(index) = self.windows.iter().position(|window| window.session() == Some(id)) {
            let window = self.windows.remove(index);
            self.back(window);
        }
    }

    /// Does what a window asked of the app.
    fn follow_asked(&mut self, ctx: &egui::Context, asked: Vec<Asked>) {
        for asked in asked {
            match asked {
                Asked::MoveOut(id) => self.move_out(ctx, id, None),
                Asked::Raise(id) => {
                    if let Some(window) = self.windows.iter().find(|window| window.session() == Some(id)) {
                        window.raise(ctx);
                    }
                }
                Asked::Shown(id) => {
                    if self.main.tabs.current() == Some(id) {
                        self.main.tabs.pick_other(id);
                    }
                    self.main.tabs.set_elsewhere(self.windowed());
                }
                Asked::Close(id) => self.close_project(ctx, id),
                // Only a project window asks it, and its frame does it.
                Asked::Back => {}
            }
        }
    }

    /// Draws each project window; one whose project closed, or that the person sent back, closes.
    fn show_windows(&mut self, ctx: &egui::Context, waits: crate::edit::Waits) {
        let mut index = 0;
        while let Some(window) = self.windows.get_mut(index) {
            let asked = window.show(ctx, &mut self.layered, waits);
            if window.ended() {
                let early = window.take_early();
                self.main.tell(early);
                self.windows.remove(index);
                self.main.tabs.set_elsewhere(self.windowed());
                continue;
            }
            if asked.contains(&Asked::Back) {
                let window = self.windows.remove(index);
                self.back(window);
                continue;
            }
            self.follow_asked(ctx, asked);
            index += 1;
        }
    }
}

/// The shell's options from `options`, its calls in flight from `calls`, a frame slower than `slow_frame` logged,
/// and the app's logo, which stays loaded while the app runs.
fn shell_options(
    ctx: &egui::Context,
    options: impl Fn() -> ShellOptions + 'static,
    calls: im_promise::Runtime,
    slow_frame: Option<Duration>,
) -> (MakeOptions, Option<TextureHandle>) {
    let options = move || {
        let mut options = options();
        options.shell = options.shell.calls(calls.clone());
        options.shell.process.slow_frame = slow_frame;
        options
    };
    let logo = ve_basics::load_icon(ctx, "scopewright-logo", ICON_PNG);
    let options: MakeOptions = match &logo {
        Some(texture) => {
            let logo = Logo::Image(ImageSource::Texture(SizedTexture::from_handle(texture)));
            Box::new(move || options().logo(logo.clone()))
        }
        None => Box::new(options),
    };
    (options, logo)
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        let _logic = logweaver_marks::span!("app.logic");
        #[cfg(unix)]
        self.close_stopped(ctx);
        self.main.shell.host_frame(frame);
        self.main.shell.logic(ctx);
        for window in &mut self.windows {
            window.logic(ctx);
        }
        self.main.close_outlived();
        #[cfg(target_arch = "wasm32")]
        if sw_capture::eventfull_store::write_queued(STORE_WRITES_MAX.into()) {
            ctx.request_repaint();
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if let Some(guard) = self.guard.take() {
            guard.first_frame_done(); // this start reached its first frame: a good start
        }
        let _frame = logweaver_marks::span!("app.frame", page: str = self.main.page().key());
        let ctx = ui.ctx().clone();
        self.main.tabs.set_elsewhere(self.windowed());
        // before the desk in front changes: the project's desk is its own from its first frame on
        self.lay_out_opened(&ctx);
        self.take_news(&ctx);
        crate::puck::frame(&ctx);
        sw_timeline_ui::allow_demo(&ctx, self.layered.settings().start.demo_loop);
        sw_timeline_ui::give_levels(&ctx, self.layered.settings().timeline.spectrogram_levels);
        sw_timeline_ui::give_lane_folds(&ctx, self.layered.settings().timeline);
        let waits = crate::edit::Waits { count: self.waiting.count(), lit: self.waiting.is_lit(&ctx) };
        let (_, asked) = self.main.frame(ui, &mut self.layered, waits);
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(news) = self.main.updates.as_mut().and_then(|u| u.take_start(&mut self.settings.last_release)) {
            self.main.shell.messages().push(Message::new(Tone::Good, news));
        }
        self.follow_settings();
        self.follow_asked(&ctx, asked);
        if let Some(arrangement) = self.arrangements.take() {
            self.restore(&ctx, &arrangement);
        }
        self.show_windows(&ctx, waits);
        self.lay_out_late(&ctx);
        self.close_asked(&ctx);
        self.ask_before_quit(&ctx);
        self.arrangements.answer(&self.main, &self.windows);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::App::save(&mut self.main.shell, storage);
        self.settings.projects_folder = self.dialogs.folders.of(PickKind::Project);
        self.settings.audio_folder = self.dialogs.folders.of(PickKind::Audio);
        self.settings.desk = Some(self.main.desk_to_resume());
        eframe::set_value(storage, eframe::APP_KEY, &self.settings);
    }

    fn on_exit(&mut self) {
        self.quit();
    }

    fn persist_egui_memory(&self) -> bool {
        eframe::App::persist_egui_memory(&self.main.shell)
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        eframe::App::raw_input_hook(&mut self.main.shell, ctx, raw_input);
    }

    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        eframe::App::clear_color(&self.main.shell, visuals)
    }
}
