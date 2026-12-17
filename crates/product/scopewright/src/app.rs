//! The window: vhrd_egui's app shell (`ve_app`) around the four pages, the Sources tree and the inspector.
//!
//! State comes in three kinds (`vhrd_egui` AGENTS.md): *settings* the user configured (persisted),
//! *visual* layout state (persisted: the shell keeps each page's tiles and the panels), *transient* caches and
//! connections (rebuilt at start, never saved).

use eframe::egui;
use egui::load::SizedTexture;
use egui::{ImageSource, TextureHandle};
use ve_app::prelude::Widget;
use ve_app::{Layout, Shell, ShellOptions, Slots};
use ve_basics::{BuildInfo, StartupGuard};
use ve_dash::{Item, Message};
use ve_theme::Tone;
use ve_theme::topbar::Logo;

use crate::DISPLAY_NAME;
use crate::pages::{self, AGENTS_TOOL, PAGES_GROUP, PAGES_TITLE, Page, SOURCES_TOOL};
use crate::session::Session;
use crate::settings::{self, Layered};
use std::sync::Arc;
use sw_actors_ui::{AgentsPanel, Waiting};
use sw_devices_ui::DevicesWidget;
use sw_panels::Opener;
use sw_session_ui::{Files, Keeper, Picker, ProjectTabs, Recoverer, SourcesPanel};
use sw_timeline_ui::TimelinePanel;

/// The app's icon, also its mark in the top bar.
const ICON_PNG: &[u8] = include_bytes!("../assets/icon_256.png");

/// What the user configured; persisted between runs through eframe storage (`app.ron`).
#[derive(Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Settings {}

/// The shell's options for Scopewright: the pages' actions, both side panels from the app; the open-widget menu
/// offers every widget the app links.
pub fn options(build: BuildInfo) -> ShellOptions {
    let options = ShellOptions::new(DISPLAY_NAME, build)
        .description(
            "A protocol analyzer and device bench for WireWeaver devices: buses, signals, power and packets on one \
             timeline.",
        )
        .actions(pages::actions())
        .actions(sw_session_ui::actions())
        .actions([sw_session_ui::open_action()])
        .slot_panels(true, true)
        .first_tool(SOURCES_TOOL);
    Page::ALL.into_iter().fold(options, |options, page| match anchor(page) {
        Some(Anchor { new, .. }) => options.page_layout(page.key(), move || Layout::Widget(new())),
        None => options,
    })
}

/// The widget a page always holds ([Page::is_anchored]).
struct Anchor {
    /// Whether a widget is it.
    is: fn(&dyn Widget) -> bool,
    /// A new one.
    new: fn() -> Box<dyn Widget>,
}

/// The widget `page` always holds: the timeline on the Timeline page, the device list on the Devices page.
fn anchor(page: Page) -> Option<Anchor> {
    match page {
        Page::Timeline => Some(Anchor {
            is: sw_timeline_ui::is_timeline,
            new: || Box::new(TimelinePanel::default()),
        }),
        Page::Devices => Some(Anchor {
            is: sw_devices_ui::is_devices,
            new: || Box::new(DevicesWidget::default()),
        }),
        Page::Library | Page::Captures => None,
    }
}

/// The machine's RAM, which `session.memory_max` takes its share of; unknown where the system does not say.
fn machine_ram() -> Option<sw_settings::Bytes> {
    #[cfg(target_os = "linux")]
    if let Ok(info) = ve_os::status::meminfo() {
        return Some(sw_settings::Bytes::new(info.total_bytes));
    }
    None
}

/// The eframe app.
pub struct App {
    shell: Shell,
    settings: Settings,
    /// The settings from their files, variables and flags (PLAT-18); the Settings window changes them.
    layered: Layered,
    /// Transient: a new session each start.
    session: Session,
    /// Transient: the calls that wait for the person, for the Agents tool's count and the bottom bar.
    waiting: Waiting,
    /// Transient: the Sources tool, its picks rebuilt each start.
    sources: SourcesPanel,
    /// Transient: the Agents tool, read again at each start; the Agents widget shows the same in the centre.
    agents_tool: AgentsPanel,
    /// Transient: the widgets the layout gains, such as a device's view an agent opened, each opened as a tab.
    opener: Opener,
    guard: Option<StartupGuard>,
    /// Transient: the socket agents connect to, open as long as the window.
    #[cfg(not(target_arch = "wasm32"))]
    agents: Option<sw_serve::McpHost>,
    /// Transient: the folder of the agents' socket and the settings it runs with, once it was taken; a change of
    /// the settings opens it again.
    #[cfg(not(target_arch = "wasm32"))]
    agents_on: Option<(std::path::PathBuf, sw_settings::McpSettings)>,
    /// Transient: the bursts settings the session's presets were last made from (TL-15).
    bursts_given: sw_settings::BurstsSettings,
    /// Transient: where the session's data lies, Save, Save as and the close ask (PLAT-8).
    keeper: Keeper,
    /// Transient: the dialogs and drops that open a file (FILE-3).
    files: Files,
    /// Transient: a tab per open session at the top; the panels follow the focused one (PLAT-8).
    tabs: ProjectTabs,
    /// Transient: the spilled untitled projects left to recover (PLAT-20).
    recoverer: Recoverer,
    /// Transient: the session settings the limits were last made from, and the machine's RAM, read at start (PLAT-8).
    session_given: (sw_settings::SessionSettings, Option<sw_settings::Bytes>),
    /// The top bar's mark; the texture lives as long as this handle.
    _logo: Option<TextureHandle>,
}

impl App {
    /// Builds the app from eframe's creation context with [`options`].
    ///
    /// `guard` is the startup crash guard from `main` (`None` in tests). `build` is the binary's build info, which
    /// the top bar's badge shows. `layered` are the settings `main` loaded.
    pub fn new(cc: &eframe::CreationContext<'_>, guard: Option<StartupGuard>, build: BuildInfo, layered: Layered) -> Self {
        Self::with_options(cc, guard, options(build), layered)
    }

    /// [`Self::new`] on the shell's `options`, such as [`options`] made the same on every machine for a test.
    pub fn with_options(cc: &eframe::CreationContext<'_>, guard: Option<StartupGuard>, options: ShellOptions, layered: Layered) -> Self {
        #[cfg(not(target_arch = "wasm32"))]
        let root = eframe::storage_dir(crate::APP_ID);
        #[cfg(target_arch = "wasm32")]
        let root = None;
        let limits = sw_commands::Limits::of(&layered.settings().session, machine_ram());
        let (session, no_project) = Session::for_this_user(root, limits);
        #[cfg(not(target_arch = "wasm32"))]
        let found = session.find_devices();
        // TODO(PLAT-9): hand the session an arranger on ve_app's `Shell::arrangement` and `Shell::arrange`, once
        // vhrd_egui has them, so a load arranges the window and a save keeps its arrangement.
        #[cfg(not(target_arch = "wasm32"))]
        let mcp = layered.settings().mcp;
        let mut app = Self::with_session(cc, guard, options, session, layered);
        if let Some(error) = no_project {
            app.warn(error);
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            if let Err(error) = found {
                app.warn(format!("No device is found: the port to the WireWeaver hub did not start: {error}"));
            }
            app.take_agents(mcp, sw_serve::socket_dir());
        }
        app
    }

    /// [`Self::with_options`] over `session`, such as one with a fixed person and record for a test. Each problem of
    /// `layered` is a warning in the bottom bar.
    pub fn with_session(
        cc: &eframe::CreationContext<'_>,
        guard: Option<StartupGuard>,
        options: ShellOptions,
        session: Session,
        layered: Layered,
    ) -> Self {
        let logo = ve_basics::load_icon(&cc.egui_ctx, "scopewright-logo", ICON_PNG);
        let options = match &logo {
            Some(texture) => options.logo(Logo::Image(ImageSource::Texture(SizedTexture::from_handle(texture)))),
            None => options,
        };
        let settings = cc.storage.and_then(|s| eframe::get_value(s, eframe::APP_KEY)).unwrap_or_default();
        // Every widget takes the session's commands and the render state from the shared context.
        let cx = sw_panels::context(session.commands().clone(), cc.wgpu_render_state.clone());
        let shell = Shell::new(cc, cx, options);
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
        for problem in layered.problems() {
            shell.messages().push(Message::new(Tone::Warn, format!("Settings: {problem}")));
        }
        let bursts_given = layered.settings().bursts.clone();
        let session_given = (layered.settings().session, machine_ram());
        for problem in session.commands().use_bursts_presets(&bursts_given) {
            shell.messages().push(Message::new(Tone::Warn, format!("Settings: {problem}")));
        }
        let commands = session.commands().clone();
        commands.use_session_settings(layered.settings().session);
        commands.use_agents_settings(layered.settings().agents());
        commands.set_widget_kinds(sw_panels::widget_kinds().map(|known| known.kind.to_owned()));
        let opener = Opener::new(Arc::new(commands.clone().served()));
        let keeper = Keeper::new(Arc::new(commands.clone().served()));
        #[cfg(not(target_arch = "wasm32"))]
        let picker = Some(Arc::new(sw_session_ui::Dialog) as Arc<dyn Picker>);
        #[cfg(target_arch = "wasm32")]
        let picker: Option<Arc<dyn Picker>> = None;
        let files = Files::new(Arc::new(commands.clone().served()), picker);
        let mut tabs = ProjectTabs::new(Arc::new(commands.clone().served()));
        tabs.set_similar_opens(layered.settings().projects.similar_opens);
        let recoverer = Recoverer::new(Arc::new(commands.clone().served()));
        let sources = SourcesPanel::new(Arc::new(commands.clone().served()), {
            let commands = commands.clone();
            Arc::new(move || commands.now())
        });
        let agents_tool = AgentsPanel::new(Arc::new(commands.clone().served()), {
            let commands = commands.clone();
            Arc::new(move || commands.now())
        });
        let now = Arc::new(move || commands.now());
        let waiting = Waiting::new(session.commands().actors().clone(), now, &cc.egui_ctx);
        Self {
            shell,
            settings,
            layered,
            session,
            waiting,
            sources,
            agents_tool,
            opener,
            guard,
            #[cfg(not(target_arch = "wasm32"))]
            agents: None,
            #[cfg(not(target_arch = "wasm32"))]
            agents_on: None,
            bursts_given,
            keeper,
            files,
            tabs,
            recoverer,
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
            return;
        }
        let host = self.session.take_agents(settings, &dir);
        match host {
            Ok(host) => self.agents = Some(host),
            Err(error) => self.warn(format!("Agents cannot connect: {error}")),
        }
    }

    /// Shows `text` as a warning in the bottom bar's messages.
    pub fn warn(&self, text: String) {
        self.shell.messages().push(Message::new(Tone::Warn, text));
    }

    /// What came since the last frame: the notices of the requests that wait, and a tab for each widget the layout
    /// gained.
    fn take_news(&mut self, ctx: &egui::Context) {
        for notice in self.waiting.poll(ctx) {
            self.shell.messages().push(Message::new(notice.tone, notice.text));
        }
        self.keeper.poll(ctx);
        self.files.poll(ctx, self.shell.jobs());
        let tabbed = self.tabs.poll(ctx);
        let notices = self.keeper.take_notices().into_iter().chain(self.files.take_notices()).chain(tabbed);
        for notice in notices {
            self.shell.messages().push(Message::new(notice.tone, notice.text));
        }
        self.recoverer.poll(ctx);
        for notice in self.recoverer.take_notices() {
            self.shell.messages().push(Message::new(notice.tone, notice.text));
        }
        for opened in self.opener.poll(ctx) {
            match opened {
                Ok(widget) => self.shell.open_widget(widget),
                Err(error) => self.warn(error),
            }
        }
    }

    /// Asks for a file through `picker` in place of the system's dialog, such as a test's answer.
    pub fn use_picker(&mut self, picker: Arc<dyn Picker>) {
        self.files.use_picker(picker);
    }

    /// The settings from their layers.
    pub fn settings(&self) -> &Layered {
        &self.layered
    }

    /// Follows a change on the Settings window: a change that was not saved is a warning, and the agents' socket, their
    /// file reach and the bursts lanes' presets take changed settings.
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
        self.session.commands().use_agents_settings(self.layered.settings().agents());
        self.tabs.set_similar_opens(self.layered.settings().projects.similar_opens);
        #[cfg(not(target_arch = "wasm32"))]
        if let Some((dir, running)) = &self.agents_on
            && *running != self.layered.settings().mcp
        {
            let dir = dir.clone();
            self.take_agents(self.layered.settings().mcp, Ok(dir));
        }
    }

    /// The window's session: the command API every panel calls.
    pub fn session(&self) -> &Session {
        &self.session
    }

    /// The shell, to read the page shown and the panels.
    pub fn shell(&self) -> &Shell {
        &self.shell
    }

    /// The page shown; the first until one is picked.
    pub fn page(&self) -> Page {
        self.shell.chrome().place().and_then(Page::of).unwrap_or(Page::Timeline)
    }

    /// Show `page`.
    pub fn show_page(&mut self, page: Page) {
        self.shell.chrome_mut().pick_place(page.key());
    }

    /// Opens the Settings window at the page `key`, such as `"mcp"` for Agents.
    pub fn open_settings(&mut self, key: &str) {
        self.shell.chrome_mut().open_settings(Some(key));
    }

    /// Opens the widget the page shown always holds when none of its tiles, floating windows or OS windows has it:
    /// after a close, or in a layout saved without it.
    fn keep_anchor(&mut self, ctx: &egui::Context) {
        let Some(Anchor { is, new }) = Page::of(self.shell.page()).and_then(anchor) else {
            return;
        };
        if !self.shell.page_widgets(self.shell.page()).any(is) {
            self.shell.open_widget(new());
            ctx.request_repaint();
        }
    }

    /// Follows what the person did with the project tabs: focus one, close one (asking when unsaved), open one.
    fn follow_tabs(&mut self, did: &ve_theme::topbar::DocTabsOutput) {
        if let Some(key) = &did.picked {
            self.tabs.pick(key);
        }
        if let Some(key) = &did.close {
            match self.tabs.session_of(key) {
                Some(id) => self.keeper.close_tab(id),
                None => self.warn(format!("The tab {key} is gone: its session closed")),
            }
        }
        if did.new {
            self.tabs.open_new();
        }
    }

    /// The page a View menu entry, a key or the command palette picked this frame.
    fn picked(out: &ve_app::ShellOutput) -> Option<Page> {
        let fired = out.fired.iter().rev().find_map(|f| Page::of_action(f.id));
        let listed = out.palette_picked.as_ref().filter(|p| p.group == PAGES_GROUP).and_then(|p| Page::of(&p.id));
        fired.or(listed)
    }
}

/// `slots` with `item`'s bottom bar entry and `content` under `id`, once there is an `item`; `slots` as they are
/// otherwise.
fn with_bottom_item<'a>(slots: Slots<'a>, item: Option<Item>, id: &'static str, content: impl FnMut(&mut egui::Ui) + 'a) -> Slots<'a> {
    match item {
        Some(item) => slots.bottom_left(item).bottom_content(id, content),
        None => slots,
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        let _logic = logweaver_marks::span!("app.logic");
        self.shell.host_frame(frame);
        self.shell.logic(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if let Some(guard) = self.guard.take() {
            guard.first_frame_done(); // this start reached its first frame: a good start
        }
        let shown = self.page();
        let _frame = logweaver_marks::span!("app.frame", page: str = shown.key());
        for page in Page::ALL {
            self.shell.actions_mut().set_checked(page.action_id(), page == shown);
        }
        self.take_news(ui.ctx());
        self.keep_anchor(ui.ctx());
        let badge = self.waiting.badge(ui.ctx());
        let blocked = self.keeper.save_blocked().map(std::borrow::Cow::Owned).map_or(Ok(()), Err);
        // spirit-level: allow(ui-disabled-without-reason) set_enabled's Err is the reason the menu shows
        self.shell.actions_mut().set_enabled(sw_session_ui::SAVE, blocked.clone());
        // spirit-level: allow(ui-disabled-without-reason) set_enabled's Err is the reason the menu shows
        self.shell.actions_mut().set_enabled(sw_session_ui::SAVE_AS, blocked);
        let no_dialog = self.files.blocked().map(std::borrow::Cow::Borrowed).map_or(Ok(()), Err);
        // spirit-level: allow(ui-disabled-without-reason) set_enabled's Err is the reason the menu shows
        self.shell.actions_mut().set_enabled(sw_session_ui::OPEN, no_dialog);
        let (storage, spilled) = (self.keeper.storage_item(), self.keeper.spilled_item());
        let saving = self.keeper.saving_item();
        let untitled = self.recoverer.item();
        let keeper = &mut self.keeper;
        let recoverer = &mut self.recoverer;
        let sources = &mut self.sources;
        let agents = &mut self.agents_tool;
        let places = pages::places(|key| self.shell.is_page_empty(key));
        let slots = Slots::new()
            .documents(self.tabs.strip())
            .nav(PAGES_TITLE, places, pages::empty)
            .tools(pages::tools(badge), |ui, tool| match tool {
                SOURCES_TOOL => sources.ui(ui),
                AGENTS_TOOL => agents.ui(ui),
                _ => {}
            })
            .right(sw_inspector_ui::INSPECTOR_TITLE, sw_inspector_ui::inspector)
            .settings(|s| settings::declare(&mut self.layered, s))
            .palette_group(PAGES_GROUP, '@', pages::palette());
        let slots = saving.into_iter().chain(storage).fold(slots, Slots::bottom_right);
        let slots = self.files.bar_items().into_iter().fold(slots, Slots::bottom_left);
        let slots = with_bottom_item(slots, spilled, sw_session_ui::SPILLED, |ui| keeper.spilled_ui(ui));
        let slots = with_bottom_item(slots, untitled, sw_session_ui::UNTITLED, |ui| recoverer.ui(ui));
        let out = self.shell.show(ui, slots);
        if let Some(clicked) = &out.bottom.clicked {
            self.files.answer(clicked);
        }
        for fired in &out.fired {
            self.keeper.fire(fired.id);
            self.files.fire(fired.id);
        }
        self.files.take_drops(ui.ctx(), |pos| sw_timeline_ui::time_at(ui.ctx(), pos));
        self.follow_tabs(&out.documents);
        self.keeper.ask_ui(ui.ctx());
        self.follow_settings();
        let start = sw_timeline_ui::take_start(ui.ctx());
        if start == Some(sw_timeline_ui::Start::Open) {
            self.files.ask();
        }
        let connect = (start == Some(sw_timeline_ui::Start::Connect)).then_some(Page::Devices);
        if let Some(page) = Self::picked(&out).or(connect) {
            self.show_page(page);
            // This frame's centre still shows the page left.
            ui.ctx().request_repaint();
        }
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::App::save(&mut self.shell, storage);
        eframe::set_value(storage, eframe::APP_KEY, &self.settings);
    }

    fn persist_egui_memory(&self) -> bool {
        eframe::App::persist_egui_memory(&self.shell)
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        eframe::App::raw_input_hook(&mut self.shell, ctx, raw_input);
    }

    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        eframe::App::clear_color(&self.shell, visuals)
    }
}
