//! The window: vhrd_egui's app shell (`ve_app`) around the four pages, the Record panel and the inspector.
//!
//! State comes in three kinds (`vhrd_egui` AGENTS.md): *settings* the user configured (persisted),
//! *visual* layout state (persisted: the shell keeps each page's tiles and the panels), *transient* caches and
//! connections (rebuilt at start, never saved).

#[cfg(not(target_arch = "wasm32"))]
mod agents;
mod areas;
mod asked;
mod closed;
mod opened;
mod paged;
mod placing;
mod quit;
mod reported;
mod scripted;
mod start;
#[cfg(not(target_arch = "wasm32"))]
mod updated;
mod windows;

pub(crate) use placing::Hunt;

use eframe::egui;
use egui::TextureHandle;
use ve_app::settings::Saved;
use ve_app::{Shell, ShellOptions};
use ve_basics::{BuildInfo, StartupGuard};
use ve_native::{WindowApp, WindowCx, WindowFrame};
use ve_theme::Tone;
use ve_theme::panel::Shown;

use crate::anchor::anchored;
use crate::arrange::Arrangements;
use crate::look::Follows;
use crate::names::DISPLAY_NAME;
use crate::pages::{self, Page, RECORD_TOOL};
use crate::project_window::{Host, ProjectWindow};
use crate::reach::Reaching;
use crate::report::Reports;
use crate::session::Session;
use crate::settings::{self, Layered};
use crate::shells::Shells;
use crate::tiler::Orders;
use crate::window::{Window, WindowFilms};
use std::path::PathBuf;
use std::sync::{Arc, MutexGuard};
use std::time::Duration;
use sw_across::{Across, Joined};
use sw_actors_ui::Waiting;
use sw_api::sw_api_types::SessionId;
use sw_panels::Opener;
use sw_scene_ui::pictures::Pictures;
use sw_scene_ui::scene::Teller;
use sw_session_ui::{Dialogs, Folders, PickKind, Picker, ProjectTabs, ReaderChoices, Saves};
use sw_settings::StartPlays;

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
    /// The folder File, Import last picked a file for a project's data from, where its dialog opens (FILE-8).
    pub data_folder: Option<PathBuf>,
    /// The code page a LabSpec file was last taken in with, as its reader names it; none: the reader finds it (DATA-13).
    pub labspec_code_page: Option<String>,
    /// The kept release that ran last, for "Updated to VERSION" after a restart into another (PLAT-48).
    pub last_release: Option<String>,
    /// The key of the main window's desk in front at the last save, which the next start goes on with (PLAT-8).
    pub desk: Option<String>,
}

/// The shell's options for Scopewright: the pages' actions, both side panels from the app, a fresh layout's left one on
/// its rail and its right one hidden; the open-widget menu offers every widget the app links.
pub fn options(build: BuildInfo) -> ShellOptions {
    options_saving(build, Saves::Disk)
}

/// [`options`] of an app whose saves reach the person's files as `saves` says: the File menu tells.
pub fn options_saving(build: BuildInfo, saves: Saves) -> ShellOptions {
    let options = ShellOptions::new(DISPLAY_NAME, build)
        .description(
            "A protocol analyzer and device bench for WireWeaver devices: buses, signals, power and packets on one \
             timeline. Claude, Codex and Gemini are products of their owners; Scopewright is not made or endorsed by \
             them.",
        )
        .over_windows(crate::areas::over_tiles)
        .actions(pages::actions())
        .actions([crate::record::action()])
        .actions(sw_areas_ui::tools::actions())
        .actions(crate::edit::actions())
        .actions([crate::storage_page::action()])
        .actions(crate::undo::actions())
        .actions(sw_session_ui::actions(saves))
        .actions(sw_session_ui::open_actions())
        .actions(sw_session_ui::project_actions(saves))
        .slot_panels(true, true)
        .first_tool(RECORD_TOOL)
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

/// The app, in its main window.
pub struct App {
    /// The main window: its shell, a tab per open session, and the panels over the app's own connection.
    main: Window,
    /// Transient: the projects shown in OS windows of their own (PLAT-8).
    windows: Vec<ProjectWindow>,
    /// Transient: the arrangements a layout or a project saves and restores.
    arrangements: Arrangements,
    /// Transient: the arrangements of the tiles agents ask for (AI-28).
    tiler: Orders,
    /// Transient: the pictures agents ask for (AI-33).
    pictures: Pictures,
    /// Transient: what the person drew around, until something took it (PLAT-79).
    areas: crate::areas::Areas,
    /// Transient: the window of a bug report (PLAT-80).
    reports: Reports,
    /// Transient: the projects opened anew and the layouts they kept, until they are laid out.
    opened: Vec<(SessionId, serde_json::Value)>,
    /// Transient: what every window is made from, such as the settings from their files, variables and flags (PLAT-18).
    host: Host,
    /// How every window asks for files, and where each kind's dialog opens.
    dialogs: Dialogs,
    settings: Saved<Settings>,
    /// Transient: the settings' values, read again when a window's Settings changed one.
    values: settings::Copy,
    /// Transient: the look of the other windows is followed.
    look: Follows,
    /// Transient: a new session each start.
    session: Session,
    /// Transient: the calls that wait for the person, for their entry on the bottom bar.
    waiting: Waiting,
    /// Transient: the messages of those calls.
    asked: asked::Asked,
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
    /// Transient: the message that agents cannot connect, until they can.
    #[cfg(not(target_arch = "wasm32"))]
    agents_off: Option<ve_dash::MessageHandle>,
    /// Transient: the start page of this PC; `None` where it has no folder to keep one in (SCR-13).
    #[cfg(not(target_arch = "wasm32"))]
    start_kept: Option<Arc<crate::start_keeper::Kept>>,
    /// Transient: the folder of the agents' socket and the settings it runs with, once it was taken; a change of
    /// the settings opens it again.
    #[cfg(not(target_arch = "wasm32"))]
    agents_on: Option<(PathBuf, sw_settings::McpSettings)>,
    /// Transient: the bursts settings the session's presets were last made from (TL-15).
    bursts_given: sw_settings::BurstsSettings,
    /// Transient: the warnings of what was left out of them.
    bursts_told: Vec<ve_dash::MessageHandle>,
    /// Transient: the session settings the limits were last made from, and the machine's RAM, read at start (PLAT-8).
    session_given: (sw_settings::SessionSettings, Option<sw_settings::Bytes>),
    /// The top bar's mark; the texture lives as long as this handle.
    _logo: Option<TextureHandle>,
    /// The main window's place among those that share the app's state.
    _joined: Joined,
}

/// The system's dialogs, which open on the folders `settings` keep.
fn dialogs_of(settings: &Settings) -> Dialogs {
    Dialogs {
        picker: own_picker(),
        folders: Folders::new(settings.projects_folder.clone(), settings.audio_folder.clone(), settings.data_folder.clone()),
        choices: ReaderChoices::new(settings.labspec_code_page.clone()),
    }
}

impl App {
    /// Builds the app in its window with [`options`].
    ///
    /// `guard` is the startup crash guard from `main` (`None` in tests). `build` is the binary's build info, which
    /// the top bar's badge shows. `layered` are the settings `main` loaded. `data` is the folder of the logs and of
    /// projects not saved yet; without one they stay in memory.
    ///
    /// # Errors
    ///
    /// When the system starts no thread for the session runtime: no call of the window could run.
    pub fn new(
        cc: &WindowCx<'_>,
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
        cc: &WindowCx<'_>,
        guard: Option<StartupGuard>,
        options: impl Fn() -> ShellOptions + Send + Sync + 'static,
        layered: Layered,
        data: Option<PathBuf>,
    ) -> std::io::Result<Self> {
        #[cfg(not(target_arch = "wasm32"))]
        let reports = data.clone().map(|data| sw_paths::Folders::under(data).reports());
        #[cfg(not(target_arch = "wasm32"))]
        let start_folder = data.clone();
        let limits = sw_commands::Limits::of(&layered.settings().session, machine_ram());
        let calls = crate::session::promise_settings(&layered.settings().calls);
        let (session, calls, no_project) = Session::for_this_user(data, limits, layered.settings().session.threads, calls)?;
        let found = session.find_devices();
        #[cfg(not(target_arch = "wasm32"))]
        let mcp = layered.settings().mcp;
        #[cfg_attr(target_arch = "wasm32", expect(unused_mut, reason = "a browser page has no folder of reports"))]
        let mut app = Self::with_session(cc, guard, options, (session, calls), layered);
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(folder) = reports {
            app.use_report_folder(folder, sw_commands::show_folder);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(folder) = start_folder {
            app.keep_start_page(&cc.egui_ctx, folder);
        }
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
        #[cfg(not(target_arch = "wasm32"))]
        if let Err(error) = crate::export_modules::start(app.session.commands()) {
            app.warn(format!("No export program is used: the system does not say where this app is: {error}"));
        }
        // a test's app, made from a session, has no 3D mouse: it would reach the system's spacenavd
        #[cfg(unix)]
        crate::puck::Puck::start_default(&cc.egui_ctx);
        Ok(app)
    }

    /// [`Self::with_options`] over `session`, its panels' calls on `calls`, such as a test's session with a fixed
    /// person and record, its calls settled by hand. Each problem of `layered` is a warning in the bottom bar.
    pub fn with_session(
        cc: &WindowCx<'_>,
        guard: Option<StartupGuard>,
        options: impl Fn() -> ShellOptions + Send + Sync + 'static,
        (session, calls): (Session, im_promise::Runtime),
        layered: Layered,
    ) -> Self {
        let joined = Across::of(&cc.egui_ctx).join(&cc.egui_ctx);
        // An answer asks for a frame of the window that made the call.
        let calls = calls.with_wake(im_promise::Wake::egui(&cc.egui_ctx));
        let shells = Shells::new(options, layered.settings().calls.slow_frame.millis().map(Duration::from));
        let (options, logo) = shells.options(&cc.egui_ctx, calls.clone());
        let mut settings = Saved::<Settings>::load(cc.storage, eframe::APP_KEY);
        // Every widget takes the session's commands and the render state from the shared context.
        let cx = sw_panels::context(session.commands().clone(), calls.clone(), (cc.egui_ctx.clone(), cc.render_state.clone()));
        let mut shell = Shell::in_window(cc, cx, options);
        settings.tell(shell.chrome_mut());
        start::tell_recovered(&shell, guard.as_ref());
        let bursts_given = layered.settings().bursts.clone();
        let session_given = (layered.settings().session, machine_ram());
        let commands = session.commands().clone();
        let bursts_told = start::give_settings(&commands, &layered, &shell);
        session.use_record_settings(layered.settings().record);
        commands.set_widget_kinds(sw_panels::widget_kinds().map(|known| known.kind.to_owned()));
        let (arrangements, pictures, reports) = start::give_desks(cc, &commands);
        crate::areas::use_commands(&cc.egui_ctx, commands.clone());
        crate::always::use_api(&cc.egui_ctx, commands.caller().promises(calls.clone()));
        let tabs = ProjectTabs::new(commands.caller().promises(calls.clone()));
        let dialogs = dialogs_of(&settings.value);
        let mut main = Window::new(shell, (&commands, &calls), tabs, dialogs.clone(), layered.settings())
            .filming(WindowFilms::new(cc, (&commands, &calls), &layered.settings().video))
            .recovering(commands.caller().promises(calls.clone()))
            .telling_takes(commands.caller().promises(calls.clone()));
        main.resume_desk(settings.value.desk.as_deref());
        // The app starts on an empty session: the start page plays on the Timeline page, whichever page was left.
        if layered.settings().start.plays() != StartPlays::Plain {
            main.show_page(Page::Timeline);
        }
        let now = Arc::new(move || commands.now());
        let waiting = Waiting::new(session.commands().actors().clone(), now, &cc.egui_ctx);
        let settings_shared = settings::Shared::new(layered);
        let values = settings_shared.copy();
        let host = Host::new(cc, joined.across().clone(), (calls.clone(), shells), settings_shared);
        let opener = Opener::new(session.commands().caller().promises(calls), session.commands().clone());
        Self {
            main,
            windows: Vec::new(),
            arrangements,
            tiler: Orders::new(&cc.egui_ctx, session.commands()),
            pictures,
            areas: crate::areas::Areas::default(),
            reports,
            opened: Vec::new(),
            host,
            dialogs,
            settings,
            values,
            look: Follows::default(),
            opener,
            reaching: Reaching::default(),
            session,
            waiting,
            asked: asked::Asked::default(),
            guard,
            quitting: None,
            ending: None,
            #[cfg(unix)]
            stopped: crate::stop::Stopped::default(),
            #[cfg(not(target_arch = "wasm32"))]
            start_kept: None,
            #[cfg(not(target_arch = "wasm32"))]
            agents: None,
            #[cfg(not(target_arch = "wasm32"))]
            agents_off: None,
            #[cfg(not(target_arch = "wasm32"))]
            agents_on: None,
            bursts_given,
            bursts_told,
            session_given,
            _logo: logo,
            _joined: joined,
        }
    }

    /// Shows `text` as a warning in the bottom bar's messages.
    pub fn warn(&self, text: String) {
        self.main.warn(text);
    }

    /// Shows `text` in the bottom bar's messages, not as a warning.
    pub fn tell(&self, text: String) {
        self.main.tell([sw_session_ui::Notice::new(Tone::Neutral, text)]);
    }

    /// What came since the last frame: the notices of the requests that wait, the main window's panels' answers,
    /// and a tab for each widget the layout gained.
    fn take_news(&mut self, ctx: &egui::Context) {
        self.asked.follow(self.main.shell.messages(), self.waiting.poll(ctx));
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
            // The bottom bar cuts a long text: the Devices page says it whole, and connects the device again.
            self.warn("The page's device did not open: the Devices page says why".to_owned());
            sw_devices_ui::show_problem(ctx, format!("The page's device did not open: {error}"));
            self.show_page(Page::Devices);
        }
        sw_scene_ui::scene::note_layout(ctx, self.opener.shown());
        self.reveal_asked();
        for arranged in self.tiler.take(ctx) {
            self.run_in(Some(arranged.order.desk.session), move |window| window.arrange(arranged));
        }
    }

    /// Asks for a file through `picker` in place of the system's dialog, such as a test's answer, in every window.
    pub fn use_picker(&mut self, picker: Arc<dyn Picker>) {
        self.main.files.use_picker(picker.clone());
        self.main.projects.use_picker(picker.clone());
        self.main.keeper.use_picker(picker.clone());
        self.dialogs.picker = Some(picker);
    }

    /// Pastes what `clipboard` holds in place of the system's, such as a test's, in the main window.
    pub fn use_clipboard(&mut self, clipboard: Arc<dyn crate::Clipboard>) {
        self.main.outside.use_clipboard(clipboard);
    }

    /// The settings from their layers.
    pub fn settings(&self) -> MutexGuard<'_, Layered> {
        self.host.settings.layered()
    }

    /// Follows a change on a Settings window: a change that was not saved is a warning, and the agents' socket, their
    /// file reach, the bursts lanes' presets and what a save keeps of the analyses take changed settings.
    fn follow_settings(&mut self) {
        for failed in self.host.settings.take_failed() {
            self.warn(format!("The setting was not saved: {failed}"));
        }
        let settings = self.values.now().clone();
        let commands = self.session.commands();
        let (session, machine) = self.session_given;
        if session != settings.session {
            self.session_given.0 = settings.session;
            commands.set_limits(sw_commands::Limits::of(&settings.session, machine));
        }
        if self.bursts_given != settings.bursts {
            for gone in self.bursts_told.drain(..) {
                gone.withdraw();
            }
            self.bursts_told = start::give_bursts(commands, &settings, &self.main.shell);
            self.bursts_given = settings.bursts.clone();
        }
        commands.use_settings(start::base(&self.host.settings.layered()));
        commands.use_session_settings(settings.session);
        commands.use_analysis_settings(settings.analysis);
        commands.use_export_settings(&settings.exports);
        commands.use_agents_settings(settings.agents());
        self.session.use_record_settings(settings.record);
        start::give_scripts(commands, &settings);
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(updates) = self.main.updates.as_mut() {
            updates.follow(crate::updates::UpdatesRead::of(&self.host.settings.layered()));
        }
        self.main.tabs.set_similar_opens(settings.projects.similar_opens);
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
}

impl WindowApp for App {
    fn logic(&mut self, ctx: &egui::Context, window: &mut WindowFrame<'_>) {
        let _logic = logweaver_marks::span!("app.logic");
        #[cfg(unix)]
        self.close_stopped(ctx);
        ve_app::host::window_frame(self.main.shell.chrome_mut(), window);
        self.main.shell.logic(ctx);
        self.main.close_outlived();
        #[cfg(target_arch = "wasm32")]
        if sw_capture::eventfull_store::write_queued(STORE_WRITES_MAX.into()) {
            ctx.request_repaint();
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, window: &mut WindowFrame<'_>) {
        if let Some(guard) = self.guard.take() {
            guard.first_frame_done(); // this start reached its first frame: a good start
        }
        let _frame = logweaver_marks::span!("app.frame", page: str = self.main.page().key());
        let ctx = ui.ctx().clone();
        // first: its picture is one of those taken next
        crate::areas::follow_drawing(&ctx);
        self.follow_areas(&ctx);
        self.pictures.frame(&ctx, self.session.commands());
        sw_scene_ui::pictures::take(&ctx);
        if let Some(films) = &mut self.main.films {
            films.frame(&ctx);
        }
        self.main.tabs.set_elsewhere(self.windowed());
        // before the desk in front changes: the project's desk is its own from its first frame on
        self.lay_out_opened();
        self.take_news(&ctx);
        self.look.frame(&ctx);
        crate::puck::frame(&ctx);
        #[cfg(not(target_arch = "wasm32"))]
        self.tell_focus(&ctx);
        self.give_start_page(&ctx);
        let shown = self.values.now();
        sw_timeline_ui::give_levels(&ctx, shown.timeline.spectrogram_levels);
        sw_timeline_ui::give_lane_folds(&ctx, shown.timeline);
        sw_timeline_ui::give_spotlight(&ctx, shown.timeline);
        sw_timeline_ui::give_xy_samples_max(&ctx, shown.timeline);
        sw_timeline_ui::give_marker_key(&ctx, shown.timeline);
        let waits = crate::edit::Waits { count: self.waiting.count(), lit: self.waiting.is_lit(&ctx) };
        self.host.across.give(waits);
        let (_, asked) = self.main.frame(ui, &self.values, waits);
        crate::areas::over(&ctx);
        sw_scene_ui::videos::shown::over(&ctx, self.session.commands());
        if let Some(films) = &mut self.main.films {
            films.over(&ctx, &mut self.values);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(news) = self.main.updates.as_mut().and_then(|u| u.take_start(&mut self.settings.value.last_release)) {
            self.main.shell.messages().push(ve_dash::Message::new(Tone::Good, news));
        }
        self.follow_settings();
        self.follow_asked(asked);
        if let Some(arrangement) = self.arrangements.take() {
            self.restore(&arrangement);
        }
        self.follow_windows(&ctx);
        self.lay_out_late(&ctx);
        self.close_asked(&ctx);
        self.tell_left_on();
        #[cfg(not(target_arch = "wasm32"))]
        self.offer_newer();
        self.tell_notices(&ctx);
        self.ask_before_quit(&ctx);
        self.arrangements.answer(&self.main, &self.windows);
        self.follow_reports(&ctx);
        let teller = Teller {
            id: self.host.id,
            viewport: window.viewport(),
            session: self.main.tabs.current(),
            is_main: true,
            commands: self.session.commands(),
            drawn: self.main.take_drawn(),
        };
        sw_scene_ui::scene::tell(&ctx, teller, (&self.main.shell, self.main.page().key(), &Page::keys()));
        self.main.tiler.answer(&ctx);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        WindowApp::save(&mut self.main.shell, storage);
        let settings = &mut self.settings.value;
        settings.projects_folder = self.dialogs.folders.of(PickKind::Project);
        settings.audio_folder = self.dialogs.folders.of(PickKind::Audio);
        settings.data_folder = self.dialogs.folders.of(PickKind::Data);
        settings.labspec_code_page = self.dialogs.choices.code_page();
        settings.desk = Some(self.main.desk_to_resume());
        self.settings.save(storage);
    }

    fn on_exit(&mut self) {
        self.quit();
    }

    fn persist_egui_memory(&self) -> bool {
        WindowApp::persist_egui_memory(&self.main.shell)
    }

    fn raw_input(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        WindowApp::raw_input(&mut self.main.shell, ctx, raw_input);
    }

    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        WindowApp::clear_color(&self.main.shell, visuals)
    }
}

/// The desktop's file dialog; the web page gives its own: [`App::use_page`].
#[cfg_attr(not(target_arch = "wasm32"), expect(clippy::unnecessary_wraps, reason = "the web has none"))]
fn own_picker() -> Option<Arc<dyn Picker>> {
    #[cfg(not(target_arch = "wasm32"))]
    return Some(Arc::new(sw_session_ui::Dialog));
    #[cfg(target_arch = "wasm32")]
    None
}
