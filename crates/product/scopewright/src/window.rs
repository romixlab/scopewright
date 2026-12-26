//! One OS window of the app (PLAT-8): its shell around the pages, and the panels that follow the session the
//! window's connection is bound to.
//!
//! The main window calls on the app's own connection and holds a tab per open session. A project window calls on a
//! connection of its own ([`sw_commands::Window`]) and shows one session, in an OS window of its own; closing it
//! brings its project back to a tab of the main window.

mod recording;

use eframe::egui;
use std::cell::Cell;
use std::sync::Arc;
use sw_actors_ui::AgentsPanel;
use sw_agent_ui::{StartAsk, is_agent};
use sw_api::sw_api_types::{RunId, SessionId};
use sw_api::sw_layouts_api::WidgetPlace;
use sw_commands::Commands;
use sw_data_ui::DataWish;
use sw_session_ui::{Dialogs, Files, Keeper, Notice, PickKind, ProjectTabs, Projects, Recoverer};
use ve_app::prelude::Widget;
use ve_app::{Layout, Shell, ShellOptions, ShellOutput, Side, Slots};
use ve_basics::actions::Fired;
use ve_dash::{BarOutput, Item, Message};

use crate::agent_panel::Starter;
use crate::agent_tiles::{self, Lifted, Which};
use crate::data_import::DataImports;
use crate::edit::{self, AgentsWindow, Waits};
use crate::inputs::Inputs;
use crate::own_tabs::{self, BESIDE_SHARE, Desks, Spot};
use crate::pages::{self, AGENT_TOOL, PAGES_GROUP, PAGES_TITLE, Page, RECORD_TOOL};
use crate::project_settings::{self, ProjectSettingsPage};
use crate::record;
use crate::record_panel::RecordTool;
use crate::settings;
use crate::starts::Starts;
use crate::tiler::{self, Tiler};
use crate::undo::UndoMenu;

/// The bottom bar's slot of the only timeline's readout (TL-233).
const TIMELINE_READOUT: &str = "timeline.readout";
/// The bottom bar's slot of the only timeline's selection tools and width (TL-233).
const TIMELINE_TOOLS: &str = "timeline.tools";
/// The bottom bar's slot of the window's drawing tools.
const WINDOW_TOOLS: &str = "window.tools";

/// The widget a page always holds ([Page::is_anchored]).
pub(crate) struct Anchor {
    /// Whether a widget is it.
    pub(crate) is: fn(&dyn Widget) -> bool,
    /// A new one.
    pub(crate) new: fn() -> Box<dyn Widget>,
}

/// The widget `page` always holds: the timeline on the Timeline page, the list of the project's data on the
/// Data page, the device list on the Devices page.
pub(crate) fn anchor(page: Page) -> Option<Anchor> {
    match page {
        Page::Timeline => Some(Anchor {
            is: sw_timeline_ui::is_timeline,
            new: || Box::new(sw_timeline_ui::TimelinePanel::default()),
        }),
        Page::Devices => Some(Anchor {
            is: sw_devices_ui::is_devices,
            new: || Box::new(sw_devices_ui::DevicesWidget::default()),
        }),
        Page::Data => Some(Anchor {
            is: sw_data_ui::is_data,
            new: || Box::new(sw_data_ui::DataWidget::default()),
        }),
        Page::Captures => None,
    }
}

/// `options` with each page's anchor as its first layout.
pub(crate) fn anchored(options: ShellOptions) -> ShellOptions {
    Page::ALL.into_iter().fold(options, |options, page| match anchor(page) {
        Some(Anchor { new, .. }) => options.page_layout(page.key(), move || Layout::Widget(new())),
        None => options,
    })
}

/// What a window's frame asks of the app, beyond the window itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Asked {
    /// Move the session of a main window's tab to an OS window of its own.
    MoveOut(SessionId),
    /// Move a project window's session back to a tab of the main window.
    Back,
    /// Bring the window of a session shown in one of its own to the front.
    Raise(SessionId),
    /// A project window shows the session now, so the main window shows another.
    Shown(SessionId),
    /// Close the project of the session, after the question about its unsaved changes.
    Close(SessionId),
    /// Go on in an agent's tile that the window showing the session, where the person clicked, does not have.
    GoOn(SessionId, StartAsk),
}

/// The parts of one window: its shell and the panels over its caller.
pub(crate) struct Window {
    pub(crate) shell: Shell,
    /// The desks of the shell, one per project.
    desks: Desks,
    /// Where the session's data lies, Save, Save as and the close ask.
    pub(crate) keeper: Keeper,
    /// The scene of the demo loop its XY view last opened for.
    demo_xy: Option<u64>,
    /// What the project in front sets for all who open it (DATA-11).
    project_settings: ProjectSettingsPage,
    /// Undo and Redo of the project in front.
    undo: UndoMenu,
    /// The dialogs and drops that open a file (FILE-3).
    pub(crate) files: Files,
    /// Save as…, Open projects folder and the recent projects.
    pub(crate) projects: Projects,
    /// The window's project tabs.
    pub(crate) tabs: ProjectTabs,
    /// The Record panel the record button opens (REC-21).
    record: RecordTool,
    /// The files dropped on the Data page (DATA-1).
    ways: sw_data_ui::Ways,
    /// The files taken into the project's data in windows of their own (DATA-6).
    data_imports: DataImports,
    /// The frame the record button was pressed in, until the next one opens or closes the Record panel: egui may draw a
    /// frame in two passes, and both see the click.
    record_pressed: Option<u64>,
    /// The connected devices, for the start page.
    starts: Starts,
    /// The arrangements of the tiles an agent asked for (AI-28).
    pub(crate) tiler: Tiler,
    /// What the record button reads: whether a session records.
    pub(crate) commands: Commands,
    /// The Agents window of the Edit menu, read again at each start.
    agents: AgentsWindow,
    /// The Agent panel, which starts an agent in a tile.
    starter: Starter,
    /// The spilled untitled projects left to recover (PLAT-20); the main window's alone.
    recoverer: Option<Recoverer>,
    /// The toasts of the sound inputs' takes (DEV-20); the main window's alone, so each shows once.
    inputs: Option<Inputs>,
    /// The updates in the top bar's badge (PLAT-48); the main window's alone, once the app gave it a source.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) updates: Option<crate::updates::Updates>,
}

/// Names the scripts that run in a session of `commands`.
fn running_scripts(commands: &Commands) -> sw_session_ui::RunningScripts {
    let commands = commands.clone();
    Arc::new(move |session| commands.running_scripts(Some(session)))
}

impl Window {
    /// The window of `shell`, its panels calling as `commands`' caller on `calls`, its tabs `tabs`, its files asked
    /// for through `dialogs`, as the `settings` say.
    pub(crate) fn new(
        shell: Shell,
        (commands, calls): (&Commands, &im_promise::Runtime),
        tabs: ProjectTabs,
        dialogs: Dialogs,
        settings: &sw_settings::Settings,
    ) -> Self {
        let caller = commands.caller().promises(calls.clone());
        let mut tabs = tabs;
        tabs.set_similar_opens(settings.projects.similar_opens);
        let now = |commands: &Commands| {
            let commands = commands.clone();
            Arc::new(move || commands.now())
        };
        Self {
            shell,
            desks: Desks::default(),
            demo_xy: None,
            keeper: Keeper::new(caller.clone(), dialogs.picker.clone()).naming_scripts(running_scripts(commands)),
            projects: Projects::new(caller.clone(), dialogs.picker.clone()),
            project_settings: ProjectSettingsPage::new(commands, caller.clone()),
            undo: UndoMenu::new(commands, caller.clone()),
            files: Files::new(caller.clone(), dialogs),
            tabs,
            record: RecordTool::new(commands, caller.clone()),
            ways: sw_data_ui::Ways::new(caller.clone()),
            data_imports: DataImports::default(),
            record_pressed: None,
            starts: Starts::new(caller.clone()),
            tiler: Tiler::new(caller.clone()),
            commands: commands.clone(),
            starter: Starter::new(commands, caller.clone()),
            agents: AgentsWindow::new(AgentsPanel::new(caller, now(commands))),
            recoverer: None,
            inputs: None,
            #[cfg(not(target_arch = "wasm32"))]
            updates: None,
        }
    }

    /// The window, also offering the spilled untitled projects left to recover (PLAT-20), calling through `api`.
    pub(crate) fn recovering(mut self, api: sw_panels::Api) -> Self {
        self.recoverer = Some(Recoverer::new(api));
        self
    }

    /// Shows `text` as a warning in the window's bottom bar.
    pub(crate) fn warn(&self, text: String) {
        self.shell.messages().push(Message::new(ve_theme::Tone::Warn, text));
    }

    /// Takes the answers of the window's panels; gives their notices.
    pub(crate) fn poll(&mut self, ctx: &egui::Context) -> Vec<Notice> {
        self.keeper.poll(ctx, self.shell.jobs());
        self.files.poll(ctx, self.shell.jobs());
        self.projects.poll(ctx);
        self.poll_record(ctx);
        self.project_settings.poll(ctx);
        if let Some(why) = self.undo.poll(ctx) {
            self.warn(why);
        }
        for why in self.starts.poll(ctx) {
            self.warn(why);
        }
        for why in self.ways.poll() {
            self.warn(why);
        }
        let tabbed = self.tabs.poll(ctx);
        let recovered = self.recoverer.as_mut().map_or_else(Vec::new, |recoverer| {
            recoverer.poll(ctx);
            recoverer.take_notices()
        });
        let notices = self
            .keeper
            .take_notices()
            .into_iter()
            .chain(self.files.take_notices())
            .chain(self.projects.take_notices());
        notices.chain(tabbed).chain(recovered).chain(self.tiler.poll()).collect()
    }

    /// Shows `notices` in the window's messages.
    pub(crate) fn tell(&self, notices: impl IntoIterator<Item = Notice>) {
        for notice in notices {
            let message = Message::new(notice.tone, notice.text);
            let message = match notice.offer {
                Some((label, id)) => message.action(label, id),
                None => message,
            };
            self.shell.messages().push(message);
        }
    }

    /// The page shown; the first until one is picked.
    pub(crate) fn page(&self) -> Page {
        self.shell.chrome().place().and_then(Page::of).unwrap_or(Page::Timeline)
    }

    /// Show `page`.
    pub(crate) fn show_page(&mut self, page: Page) {
        self.shell.chrome_mut().pick_place(page.key());
    }

    /// The tabs of session `id`'s project, for the project to keep; `None` when the window has no desk of it.
    pub(crate) fn tabs_of(&self, id: SessionId) -> Option<serde_json::Value> {
        own_tabs::of(&self.shell, id)
    }

    /// Lays out the desk of session `id` as `kept`, the parts its project kept.
    ///
    /// # Errors
    ///
    /// As [`Desks::lay_out`].
    pub(crate) fn lay_out(&mut self, id: SessionId, kept: Vec<serde_json::Value>) -> Result<(), ve_app::ArrangementError> {
        self.desks.lay_out(&mut self.shell, id, kept)
    }

    /// Lays out the desk of session `id` as `kept`, a saved layout of the whole window, agents' tiles included.
    ///
    /// # Errors
    ///
    /// As [`Desks::lay_out_whole`].
    pub(crate) fn lay_out_whole(&mut self, id: SessionId, kept: serde_json::Value) -> Result<(), ve_app::ArrangementError> {
        self.desks.lay_out_whole(&mut self.shell, id, vec![kept])
    }

    /// Closes the desk of session `id`, which another window shows now.
    pub(crate) fn close_desk(&mut self, id: SessionId) {
        let closed = self.desks.close(&mut self.shell, id);
        self.say_fresh(closed);
    }

    /// The agents' tiles of the desk in front, for another window: this one is to go.
    pub(crate) fn lift_agents(&mut self) -> Option<Lifted> {
        let owner = self.shell.owner().to_owned();
        agent_tiles::lift(&mut self.shell, &owner, Which::All).unwrap_or_else(|error| {
            self.warn(format!("The agents' tiles do not move: {error}"));
            None
        })
    }

    /// Takes in the agents' tiles `lifted` of another window; they show from the next frame on.
    pub(crate) fn take_agents(&mut self, lifted: Option<Lifted>) {
        if let Some(lifted) = lifted {
            self.desks.take_in(lifted);
        }
    }

    /// The desk in front with every tile, for a saved layout; `None` for one that cannot be read.
    pub(crate) fn desk_shown(&self) -> Option<serde_json::Value> {
        self.shell.arrangement_of(self.shell.owner(), |widget, _| !sw_timeline_ui::is_demo_xy(widget)).ok()
    }

    /// Goes on with the desk in front at the end of the last run, `was`, for the session shown first.
    pub(crate) fn resume_desk(&mut self, was: Option<&str>) {
        let resumed = self.desks.resume(&mut self.shell, was, self.commands.focused());
        self.say_fresh(resumed);
    }

    /// Brings the desk of the session the window shows to the front, and closes those of closed projects.
    pub(crate) fn show_desk(&mut self) {
        let shown = self.desks.show(&mut self.shell, &self.commands);
        self.say_fresh(shown);
    }

    /// Warns when `laid_out` failed, which leaves a fresh desk.
    fn say_fresh(&self, laid_out: Result<(), ve_app::ArrangementError>) {
        if let Err(error) = laid_out {
            self.warn(format!("The tiles open before are not restored: {error}"));
        }
    }

    /// The session whose store holds `run`: the one shown when it does; `None` when no open one does.
    pub(crate) fn session_with(&self, run: RunId) -> Option<SessionId> {
        self.commands.holding(run, None).map(|held| held.session)
    }

    /// The key of the desk the next start goes on with.
    pub(crate) fn desk_to_resume(&self) -> String {
        self.desks.to_resume(&self.shell)
    }

    /// Opens `widget` on the desk of session `of`, of the one shown when `None`: as its placement says, else as a tab in
    /// front. The demo's XY view is a tile beside the timeline instead, which stays in front (PLAT-60).
    pub(crate) fn open_widget(&mut self, of: Option<SessionId>, (widget, spot): (Box<dyn Widget>, Option<Spot>)) {
        // an agent's tile stands on the desk in front, whichever project asks for it
        let of = of.filter(|_| !is_agent(&*widget)).unwrap_or_else(|| self.commands.focused());
        let beside = self.commands.is_demo(of) && sw_timeline_ui::is_xy(&*widget);
        let default = if beside { WidgetPlace::Beside } else { WidgetPlace::Tab };
        self.desks.open_on(&mut self.shell, of, (widget, spot.unwrap_or(Spot::of(default))));
    }

    /// Closes the tiles, on every page, whose project closed; those of no project stay.
    pub(crate) fn close_outlived(&mut self) {
        if self.shell.widgets().any(sw_panels::outlived_project) {
            self.shell.retain(|widget, _| !sw_panels::outlived_project(widget));
        }
    }

    /// Opens the widget the page shown always holds when none of its tiles, floating windows or OS windows has it:
    /// after a close, or in a layout saved without it. A page the project never showed gets it with its fresh layout.
    fn keep_anchor(&mut self, ctx: &egui::Context) {
        let Some(Anchor { is, new }) = Page::of(self.shell.page()).and_then(anchor) else {
            return;
        };
        let page = self.shell.page();
        let never_shown = self.shell.page_widgets(page).next().is_none() && !self.shell.is_page_empty(page);
        if never_shown || self.shell.page_widgets(page).any(is) {
            return;
        }
        if self.shell.page_widgets(page).next().is_some() && self.shell.page_widgets(page).all(is_agent) {
            // a page of the project shown for the first time, where the agents' tiles are already
            self.shell.open_widget_beside(new(), Side::Left, 1.0 - BESIDE_SHARE);
        } else {
            self.shell.open_widget(new());
        }
        ctx.request_repaint();
    }

    /// Opens the demo loop's XY view beside the timeline as a scene that has one begins, and closes it with the scene
    /// (PLAT-59). One the person closed stays closed until the next such scene.
    fn follow_demo(&mut self, ctx: &egui::Context) {
        let scene = sw_timeline_ui::demo_xy_scene(ctx, self.commands.focused());
        // The tile belongs on the Timeline page: a scene that began as the person left it waits for them.
        let waits = scene.is_some() && self.shell.page() != Page::Timeline.key();
        if scene == self.demo_xy || waits {
            return;
        }
        self.demo_xy = scene;
        if self.shell.widgets().any(sw_timeline_ui::is_demo_xy) {
            self.shell.retain(|widget, _| !sw_timeline_ui::is_demo_xy(widget));
        }
        if scene.is_some() {
            self.shell
                .open_widget_beside(Box::<sw_timeline_ui::DemoXyWidget>::default(), Side::Right, BESIDE_SHARE);
        }
    }

    /// Runs the File menu's action `id`. An untitled session has no file of its own to save to: Save asks where, as
    /// Save as does, except on a page that downloads.
    fn fire(&mut self, id: &str) {
        let asks = id == sw_session_ui::SAVE && !self.keeper.saves_at_once();
        let id = if asks { sw_session_ui::SAVE_AS } else { id };
        self.keeper.fire(id);
        self.files.fire(id);
        self.projects.fire(id);
    }

    /// Draws the window in `ui` and follows what the person did there. `waits` are the calls waiting for the person;
    /// `settings` the values it reads and its Settings window changes.
    pub(crate) fn frame(&mut self, ui: &mut egui::Ui, settings: &settings::Copy, waits: Waits) -> (ShellOutput, Vec<Asked>) {
        self.show_desk();
        // before anything draws: another project in front brings its own
        sw_timeline_ui::give_project_timeline(ui.ctx(), self.commands.own_timeline(self.commands.focused()));
        let shown = self.page();
        for page in Page::ALL {
            self.shell.actions_mut().set_checked(page.action_id(), page == shown);
        }
        self.keep_anchor(ui.ctx());
        self.follow_demo(ui.ctx());
        self.enable_actions();
        self.undo.check(ui.ctx(), &mut self.shell);
        self.agents.check(&mut self.shell);
        let demo = self.tabs.current().filter(|&id| sw_timeline_ui::demo_plays_over(ui.ctx(), id));
        self.tabs.set_stand_in(demo.map(|id| (id, sw_timeline_ui::DEMO_NAME)));
        let goes_on = self.follow_starter(ui.ctx());
        let out = self.show(ui, settings, waits);
        // a project window's tiles look for their projects as it draws
        self.close_outlived();
        self.agents.show(ui.ctx(), self.shell.chrome().scope());
        self.follow_bar(&out.bottom);
        let closes = self.follow_fired(ui.ctx(), &out.fired);
        self.take_drops(ui.ctx());
        let mut asked = self.follow_tabs(ui.ctx(), &out.documents);
        asked.extend(closes);
        asked.extend(goes_on);
        for file in self.files.take_reports() {
            crate::report::open_file(ui.ctx(), file);
        }
        self.follow_data(ui.ctx());
        self.keeper.ask_ui(ui.ctx());
        self.files.dialog_ui(ui.ctx());
        self.projects.dialog_ui(ui.ctx());
        sw_panels::notice::show(ui.ctx());
        sw_timeline_ui::glide_to_runs(ui.ctx(), &self.files.take_imported());
        let connect = self.follow_start(ui.ctx());
        let devices = self.follow_record(ui.ctx());
        self.follow_wish(ui.ctx());
        if let Some(page) = picked(&out).or(connect).or(devices) {
            self.show_page(page);
            // This frame's centre still shows the page left.
            ui.ctx().request_repaint();
        }
        (out, asked)
    }

    /// Opens the import window of each file picked for the project's data, and shows the one of the project in front.
    fn follow_data(&mut self, ctx: &egui::Context) {
        for file in self.files.take_data() {
            if let Err(why) = self.data_imports.open(&self.commands, file) {
                self.warn(why);
            }
        }
        let notices = self.data_imports.ui(ctx, &self.commands);
        self.tell(notices);
    }

    /// Takes the files dropped on the window: on the Data page into the project's data, but for those
    /// that open as anywhere else: a project, a sound, a bug report.
    fn take_drops(&mut self, ctx: &egui::Context) {
        if self.page() == Page::Data {
            let dropped = ctx.input_mut(|input| std::mem::take(&mut input.raw.dropped_files));
            let (opened, kept): (Vec<_>, Vec<_>) = dropped.into_iter().partition(|file| sw_session_ui::opens(file.path()));
            self.ways.take(kept.into_iter().map(|file| file.path().to_path_buf()));
            ctx.input_mut(|input| input.raw.dropped_files = opened);
        }
        self.files.take_drops(ctx, |pos| drop_at(ctx, pos));
    }

    /// Follows a click or a choice on the bottom bar.
    fn follow_bar(&mut self, did: &BarOutput) {
        if let Some(clicked) = &did.clicked {
            if clicked == edit::WAITING {
                self.agents.open();
            }
            if clicked == crate::drawing::KEY {
                self.shell.chrome_mut().open_settings(Some(crate::drawing::KEY));
            }
            self.files.answer(clicked);
        }
        if did.action.as_deref() == Some(tiler::UNDO) {
            let refused = self.tiler.undo();
            self.tell(refused);
        }
        if let Some(action) = &did.action {
            self.agents.open_at(action);
        }
        let offered = did.action.as_deref() == Some(sw_session_ui::SAVE_AS);
        if self.keeper.take_save_as() || offered {
            self.fire(sw_session_ui::SAVE_AS);
        }
        // a choice of the bottom bar lists a few places: one past u8 is none of them
        if let Some((id, index)) = &did.chosen
            && let Ok(index) = u8::try_from(*index)
        {
            self.files.choose(id, sw_api::sw_api_types::ww_si::Index::new(index));
        }
    }

    /// Runs the actions `fired` in the menus, by a key or in the palette; the close of the project, if one asked for it.
    fn follow_fired(&mut self, ctx: &egui::Context, fired: &[Fired]) -> Option<Asked> {
        let mut closes = None;
        for fired in fired {
            if fired.id == record::OPEN {
                self.record_at(ctx, None);
                continue;
            }
            match sw_areas_ui::tools::fire(ctx, fired.id, sw_timeline_ui::has_timeline(ctx)) {
                Ok(true) => continue,
                Ok(false) => {}
                Err(why) => {
                    sw_panels::notice::raise(ctx, "The tool was not taken", why);
                    continue;
                }
            }
            if fired.id == edit::REPORT {
                crate::report::open(ctx, None);
                continue;
            }
            if self.undo.fire(ctx, fired) {
                continue;
            }
            if let Some(key) = &fired.key {
                self.projects.pick(fired.id, key);
                continue;
            }
            match self.agents.fire(fired.id, &mut self.shell) {
                Ok(true) => {
                    // this frame drew the windows as they were
                    ctx.request_repaint();
                    continue;
                }
                Ok(false) => {}
                Err(why) => {
                    self.warn(format!("Settings did not open: {why}"));
                    continue;
                }
            }
            if fired.id == sw_session_ui::CLOSE {
                sw_timeline_ui::end_demo(ctx);
                closes = self.tabs.current().map(Asked::Close);
                continue;
            }
            self.fire(fired.id);
        }
        closes
    }

    /// Follows a click on the empty timeline's ways to start; the page it shows, if any.
    fn follow_start(&mut self, ctx: &egui::Context) -> Option<Page> {
        match sw_timeline_ui::take_start(ctx, |id| id == self.commands.focused())? {
            sw_timeline_ui::Start::OpenDevice => {
                if let Err(why) = self.starts.open_device() {
                    self.warn(why);
                }
            }
            sw_timeline_ui::Start::OpenProject => self.files.ask_project(),
            sw_timeline_ui::Start::ImportAudio => self.files.ask_audio(),
            sw_timeline_ui::Start::Demo => self.tabs.open_demo(),
            sw_timeline_ui::Start::Record => self.record_at(ctx, None),
            sw_timeline_ui::Start::Connect => return Some(Page::Devices),
        }
        None
    }

    /// Does what the Data page asked for.
    fn follow_wish(&mut self, ctx: &egui::Context) {
        let Some(wish) = sw_data_ui::take_wish(ctx, |id| id == self.commands.focused()) else {
            return;
        };
        match wish {
            DataWish::Import => self.files.ask_data(),
            DataWish::Entry(path) => crate::data_page::open_entry(&mut self.shell, &path),
            DataWish::Settings => self.shell.chrome_mut().open_settings(Some(project_settings::PAGE)),
            DataWish::Script(script) => crate::data_page::open_script(&mut self.shell, script),
            // TODO(DATA-1): open the view of a step.
            DataWish::Step(_) => self.warn("Running a step on an entry is not built yet".to_owned()),
        }
        ctx.request_repaint();
    }

    /// Save, Save as and Open, each off with its reason when it cannot run.
    fn enable_actions(&mut self) {
        let blocked = self.keeper.save_blocked().map(std::borrow::Cow::Owned).map_or(Ok(()), Err);
        let no_save_dialog = blocked
            .clone()
            .and(self.projects.save_as_blocked().map(std::borrow::Cow::Borrowed).map_or(Ok(()), Err));
        let save = if self.keeper.saves_at_once() {
            blocked
        } else {
            no_save_dialog.clone()
        };
        // spirit-level: allow(ui-disabled-without-reason) set_enabled's Err is the reason the menu shows
        self.shell.actions_mut().set_enabled(sw_session_ui::SAVE, save);
        // spirit-level: allow(ui-disabled-without-reason) set_enabled's Err is the reason the menu shows
        self.shell.actions_mut().set_enabled(sw_session_ui::SAVE_AS, no_save_dialog);
        self.shell.actions_mut().set_dynamic(self.projects.menu());
        for (id, why) in [
            (sw_session_ui::OPEN_FOLDER, self.projects.folder_blocked()),
            (sw_session_ui::OPEN, self.files.blocked(PickKind::Project)),
            (sw_session_ui::IMPORT_AUDIO, self.files.blocked(PickKind::Audio)),
            (sw_session_ui::IMPORT_DATA, self.files.blocked(PickKind::Data)),
            (sw_session_ui::IMPORT_CSV, Some(sw_session_ui::NO_CSV)),
            (sw_session_ui::IMPORT_PCAP, Some(sw_session_ui::NO_PCAP)),
            (sw_session_ui::IMPORT_LOG, Some(sw_session_ui::NO_LOG)),
        ] {
            let may = why.map(std::borrow::Cow::Borrowed).map_or(Ok(()), Err);
            // spirit-level: allow(ui-disabled-without-reason) set_enabled's Err is the reason the menu shows
            self.shell.actions_mut().set_enabled(id, may);
        }
    }

    /// Opens what was asked for in the Agent panel in an earlier frame; what the app is to do for it.
    fn follow_starter(&mut self, ctx: &egui::Context) -> Option<Asked> {
        let asked = self.starter.take(ctx)?;
        self.show_agent(ctx, asked)
    }

    /// The shell with the window's slots.
    fn show(&mut self, ui: &mut egui::Ui, settings: &settings::Copy, waits: Waits) -> ShellOutput {
        self.toggle_record(ui.ctx());
        let record_open = self.is_record_open();
        let (storage, place) = (self.keeper.storage_item(), self.keeper.place_item());
        let untitled = self.recoverer.as_ref().and_then(Recoverer::item);
        let keeper = &mut self.keeper;
        let recoverer = &mut self.recoverer;
        let (panel, commands) = (&mut self.record, &self.commands);
        let recording = settings.values().record;
        let starter = &mut self.starter;
        let project_settings = &mut self.project_settings;
        let pressed = Cell::new(false);
        let places = pages::places(|key| self.shell.is_page_empty(key));
        let timeline = sw_timeline_ui::app_bar(ui.ctx());
        sw_areas_ui::tools::tell(ui.ctx(), self.shell.actions_mut(), sw_timeline_ui::has_timeline(ui.ctx()));
        let ctx = ui.ctx().clone();
        let slots = Slots::new()
            .documents(self.tabs.strip(ui))
            .nav(PAGES_TITLE, places, pages::empty)
            .tools(pages::tools(), |ui, tool| {
                if tool == RECORD_TOOL {
                    panel.ui(ui, recording);
                }
                if tool == AGENT_TOOL {
                    starter.ui(ui);
                }
            })
            .right(sw_inspector_ui::INSPECTOR_TITLE, sw_inspector_ui::inspector)
            .settings(|s| {
                settings.shared().declare(&ctx, s);
                project_settings.declare(s, settings.values());
            })
            .palette_group(PAGES_GROUP, '@', pages::palette());
        // the first of the bar's left, on every page
        let transport = sw_timeline_ui::transport(ui.ctx(), record::key(commands, record_open));
        let slots = slots
            .bottom_left(record::item(&transport))
            .bottom_content(record::TRANSPORT, |ui| pressed.set(transport.ui(ui)));
        let slots = with_timeline_bar(slots, timeline, ui.ctx());
        let slots = storage
            .into_iter()
            .chain(edit::waiting_item(waits))
            .chain(edit::writing_item(&commands.track_writers()))
            .chain(crate::drawing::item(&ctx))
            .fold(slots, Slots::bottom_right);
        let slots = self.files.bar_items().into_iter().fold(slots, Slots::bottom_left);
        let slots = match place {
            Some((id, item)) => with_bottom_item(slots, Some(item), id, |ui| keeper.place_ui(ui)),
            None => slots,
        };
        let slots = with_bottom_item(slots, untitled, sw_session_ui::UNTITLED, |ui| {
            if let Some(recoverer) = recoverer.as_mut() {
                recoverer.ui(ui);
            }
        });
        #[cfg(not(target_arch = "wasm32"))]
        let slots = match self.updates.as_ref() {
            Some(updates) => slots.badge(updates.badge(ui.ctx())),
            None => slots,
        };
        let out = self.shell.show(ui, slots);
        if pressed.get() {
            self.record_pressed = Some(ui.ctx().cumulative_frame_nr());
            ui.ctx().request_repaint();
        }
        out
    }

    /// Follows what the person did with the project tabs: focus one, close one (asking when unsaved), open one,
    /// move one to a window of its own or back. A close or a new project ends the demo loop for the run.
    fn follow_tabs(&mut self, ctx: &egui::Context, did: &ve_theme::topbar::DocTabsOutput) -> Vec<Asked> {
        let mut asked = Vec::new();
        if let Some(key) = &did.picked {
            match self.tabs.session_of(key) {
                Some(id) if self.tabs.is_elsewhere(id) => asked.push(Asked::Raise(id)),
                _ => self.tabs.pick(key),
            }
        }
        if let Some(key) = &did.close {
            sw_timeline_ui::end_demo(ctx);
            match self.tabs.session_of(key) {
                Some(id) => asked.push(Asked::Close(id)),
                None => self.warn(format!("The tab {key} is gone: its session closed")),
            }
        }
        if let Some(rename) = &did.rename {
            self.tabs.rename(&rename.document, &rename.name);
        }
        if did.new {
            // The empty untitled session the loop played in is the new project: no second one opens beside it.
            let in_demo = self.tabs.current().is_some_and(|id| sw_timeline_ui::demo_plays_over(ctx, id));
            sw_timeline_ui::end_demo(ctx);
            if !in_demo {
                self.tabs.open_new();
            }
        }
        if let Some(pick) = &did.menu {
            asked.extend(self.follow_tab_menu(pick));
        }
        asked
    }

    /// Follows entry `pick` of a project tab's menu: move the project out or back, or give it a colour.
    fn follow_tab_menu(&mut self, pick: &ve_theme::topbar::DocMenuPick) -> Option<Asked> {
        match (pick.entry.as_str(), self.tabs.session_of(&pick.document)) {
            (entry, Some(id)) if entry == sw_session_ui::OWN_WINDOW.0 => Some(Asked::MoveOut(id)),
            (entry, Some(_)) if entry == sw_session_ui::BACK.0 => Some(Asked::Back),
            (entry, Some(id)) => {
                if let Some(index) = sw_session_ui::colour_of(entry) {
                    self.tabs.set_colour(id, index);
                }
                None
            }
            (_, None) => {
                self.warn(format!("The tab {} is gone: its session closed", pick.document));
                None
            }
        }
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

/// Puts the window's drawing tools at the right of the bottom bar, on every page (PLAT-79), and beside them the parts of the
/// only timeline shown, `bar`: its selection's chip and width, its readout at the left.
fn with_timeline_bar<'a>(slots: Slots<'a>, bar: Option<sw_timeline_ui::AppBar>, ctx: &egui::Context) -> Slots<'a> {
    let tools = sw_timeline_ui::window_tools(ctx);
    let item = Item::slot(WINDOW_TOOLS, "Drawing tools", tools.width(ctx)).flush();
    let slots = slots.bottom_right(item).bottom_content(WINDOW_TOOLS, move |ui| tools.ui(ui));
    let Some(bar) = bar else { return slots };
    let selection = bar.clone();
    let item = Item::slot(TIMELINE_TOOLS, "Timeline selection", bar.tools_width(ctx)).flush();
    let slots = slots.bottom_right(item).bottom_content(TIMELINE_TOOLS, move |ui| selection.tools_ui(ui));
    match bar.readout_width(ctx) {
        Some(width) => slots
            .bottom_left(Item::slot(TIMELINE_READOUT, "Timeline readout", width))
            .bottom_content(TIMELINE_READOUT, move |ui| bar.readout_ui(ui)),
        None => slots,
    }
}

/// The page a View menu entry, a key or the command palette picked this frame.
fn picked(out: &ShellOutput) -> Option<Page> {
    let fired = out.fired.iter().rev().find_map(|f| Page::of_action(f.id));
    let listed = out.palette_picked.as_ref().filter(|p| p.group == PAGES_GROUP).and_then(|p| Page::of(&p.id));
    fired.or(listed)
}

/// Where a file dropped at `pos` goes: onto the sound lane under it as its zone says, else from the time under it on
/// the timeline's lanes (FILE-4).
fn drop_at(ctx: &egui::Context, pos: egui::Pos2) -> sw_session_ui::DropAt {
    use sw_session_ui::{DropAt, Place};
    use sw_timeline_ui::Zone;
    if let Some(onto) = sw_timeline_ui::onto_at(ctx, pos) {
        let place = match onto.zone {
            Zone::At => Place::At,
            Zone::Append => Place::Append,
            Zone::FileTime => Place::FileTime,
            Zone::NewTrack => Place::NewTrack,
        };
        return DropAt::Onto { track: onto.track, place, at: onto.at };
    }
    sw_timeline_ui::time_at(ctx, pos).map_or(DropAt::Off, DropAt::Time)
}
