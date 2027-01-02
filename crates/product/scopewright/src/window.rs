//! One OS window of the app (PLAT-8): its shell around the pages, and the panels that follow the session the
//! window's connection is bound to.
//!
//! The main window calls on the app's own connection and holds a tab per open session. A project window calls on a
//! connection of its own ([`sw_commands::Window`]) and shows one session, in an OS window of its own; closing it
//! brings its project back to a tab of the main window.

mod desks;
mod films;
mod follow;
mod inspecting;
mod links;
mod messages;
mod module_calls;
mod recording;

use eframe::egui;
use std::cell::Cell;
use std::sync::Arc;
use sw_actors_ui::AgentsPanel;
use sw_agent_ui::{StartAsk, is_agent};
use sw_api::sw_api_types::SessionId;
use sw_camera_in_ui::{OPEN_CAMERAS, OpenCameras};
use sw_commands::Commands;
use sw_poses_ui::ModelImports;
use sw_session_ui::{Dialogs, Files, Keeper, LastRun, Notice, PickKind, ProjectTabs, Projects, Recoverer};
use ve_app::{Shell, ShellOutput, Side, Slots};
use ve_dash::{Item, Message};

use crate::agent_panel::Starter;
use crate::anchor::{Anchor, anchor};
use crate::data_import::DataImports;
use crate::data_outside::DataOutside;
use crate::dbc::DbcFiles;
use crate::edit::{self, AgentsWindow, Waits};
use crate::example_data::PutExampleData;
use crate::inputs::Inputs;
use crate::keep_now::KeepNow;
use crate::links::Links;
use crate::own_tabs::{BESIDE_SHARE, Desks};
use crate::pages::{self, AGENT_TOOL, PAGES_GROUP, PAGES_TITLE, Page, RECORD_TOOL};
use crate::project_settings::ProjectSettingsPage;
use crate::record;
use crate::record_panel::RecordTool;
use crate::settings;
use crate::sharing::{SHARE_TOOL, Sharing};
use crate::starts::Starts;
use crate::storage_page::StoragePage;
use crate::terminals::{TERMINALS_GROUP, Terminals};
use crate::tile_picture::TilePicture;
use crate::tiler::Tiler;
use crate::undo::UndoMenu;
use sw_scene_ui::scene;

pub(crate) use films::WindowFilms;

/// The bottom bar's slot of the only timeline's readout (TL-233).
const TIMELINE_READOUT: &str = "timeline.readout";
/// The bottom bar's slot of the only timeline's selection tools and width (TL-233).
const TIMELINE_TOOLS: &str = "timeline.tools";
/// The bottom bar's slot of the window's drawing tools.
const WINDOW_TOOLS: &str = "window.tools";

/// What a window's frame asks of the app, beyond the window itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Asked {
    /// Move the session of a main window's tab to an OS window of its own.
    MoveOut(SessionId),
    /// Move a project window's session back to a tab of the main window.
    Back,
    /// Bring the window of a session shown in one of its own to the front.
    Raise(SessionId),
    /// A project window shows the session now, so the main window shows another.
    Shown(SessionId),
    /// Take the message of a call that is over away.
    Clear(sw_api::sw_api_types::ApprovalId),
    /// Close the project of the session, after the question about its unsaved changes.
    Close(SessionId),
    /// Go on in an agent's tile that the window showing the session, where the person clicked, does not have.
    GoOn(SessionId, StartAsk),
    /// Bring the terminal of a port to the front, or open it where the session is shown (UART-5).
    Terminal(SessionId, sw_terminal_ask::TerminalAsk),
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
    /// What the project in front keeps beside what its timeline shows (FILE-24).
    storage_page: StoragePage,
    /// Undo and Redo of the project in front.
    undo: UndoMenu,
    keep_now: KeepNow,
    tile_picture: TilePicture,
    /// The dialogs and drops that open a file (FILE-3).
    pub(crate) files: Files,
    /// The links to places that the window opens (PLAT-86).
    pub(crate) links: Links,
    /// The Share panel, and in the main window the links it is about (SHR-1).
    pub(crate) sharing: Sharing,
    /// The DBC files dropped or picked, and the logs they came with (CAN-6).
    pub(crate) dbc: DbcFiles,
    /// Save as…, Open projects folder and the recent projects.
    pub(crate) projects: Projects,
    /// The messages of the saves that failed.
    failed_saves: messages::FailedSaves,
    /// The window's project tabs.
    pub(crate) tabs: ProjectTabs,
    /// The Record panel the record button opens (REC-21).
    record: RecordTool,
    /// The cameras that are open, in the bottom bar (CAM-4).
    open_cameras: OpenCameras,
    /// The files dropped on the Data page, and what is pasted there (DATA-1).
    pub(crate) outside: DataOutside,
    /// The example data on its way into a project (DATA-1).
    example_data: PutExampleData,
    /// The modules in use when the importers of the menu were listed (FILE-26).
    importers_of: Option<sw_export_programs::Revision>,
    /// The modules in use when their menu was made, and why no file could be asked for then (DATA-25).
    module_menu_of: Option<(sw_export_programs::Revision, Option<&'static str>)>,
    /// The calls of modules that the person chose in a menu (DATA-26).
    module_calls: sw_module_menus::ModuleCalls,
    /// The files taken into the project's data in windows of their own (DATA-6).
    data_imports: DataImports,
    /// The robots and meshes on their way into a project (FILE-32).
    pub(crate) models: ModelImports,
    /// The frame the record button was pressed in, until the next one opens or closes the Record panel: egui may draw a
    /// frame in two passes, and both see the click.
    record_pressed: Option<u64>,
    /// The connected devices, for the start page.
    starts: Starts,
    /// The serial ports a terminal opens on.
    pub(crate) terminals: Terminals,
    /// The arrangements of the tiles an agent asked for (AI-28).
    pub(crate) tiler: Tiler,
    /// The tiles on the screen as it was drawn last, until they are told.
    drawn: Vec<scene::Tile>,
    /// What the record button reads: whether a session records.
    pub(crate) commands: Commands,
    /// The Agents window of the Edit menu, read again at each start.
    agents: AgentsWindow,
    /// The Agent panel, which starts an agent in a tile.
    starter: Starter,
    /// The right panel: what is picked, and every value at the playhead (TL-382).
    inspector: sw_inspector_ui::Inspector,
    /// The spilled untitled projects left to recover (PLAT-20); the main window's alone.
    recoverer: Option<Recoverer>,
    /// How the last run ended, until it is read (PLAT-85); told in the main window alone.
    pub(crate) last_run: LastRun,
    /// The toasts of the sound inputs' takes (DEV-20); the main window's alone, so each shows once.
    inputs: Option<Inputs>,
    /// The films of the app (PLAT-82); the main window's alone.
    pub(crate) films: Option<WindowFilms>,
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
        let choices = dialogs.choices.clone();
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
            storage_page: StoragePage::new(caller.clone()),
            undo: UndoMenu::new(commands, caller.clone()),
            keep_now: KeepNow::new(commands, caller.clone()),
            tile_picture: TilePicture::new(caller.clone()),
            files: Files::new(caller.clone(), dialogs),
            links: Links::new(commands, caller.clone()),
            sharing: Sharing::new(commands, caller.clone()),
            dbc: DbcFiles::new(caller.clone()),
            failed_saves: messages::FailedSaves::default(),
            tabs,
            record: RecordTool::new(commands, caller.clone()),
            open_cameras: OpenCameras::new(caller.clone(), commands.clone()),
            outside: DataOutside::default(),
            example_data: PutExampleData::new(caller.clone()),
            importers_of: None,
            module_menu_of: None,
            module_calls: sw_module_menus::ModuleCalls::new(commands.clone(), calls.clone()),
            data_imports: DataImports::new(choices),
            models: ModelImports::new(caller.clone(), commands.clone()),
            record_pressed: None,
            starts: Starts::new(caller.clone()),
            terminals: Terminals::new(caller.clone()),
            tiler: Tiler::new(caller.clone()),
            commands: commands.clone(),
            starter: Starter::new(commands, caller.clone()),
            inspector: sw_inspector_ui::Inspector::new(caller.clone(), commands.clone()),
            last_run: LastRun::new(caller.clone()),
            agents: AgentsWindow::new(AgentsPanel::new(caller, now(commands))),
            recoverer: None,
            inputs: None,
            films: None,
            drawn: Vec::new(),
            #[cfg(not(target_arch = "wasm32"))]
            updates: None,
        }
    }

    /// The window, also offering the spilled untitled projects left to recover (PLAT-20), calling through `api`.
    pub(crate) fn recovering(mut self, api: sw_panels::Api) -> Self {
        self.recoverer = Some(Recoverer::new(api));
        self
    }

    /// The window, also showing the app's `films`.
    pub(crate) fn filming(mut self, films: WindowFilms) -> Self {
        self.films = Some(films);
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
        self.end_failed_saves();
        self.poll_record(ctx);
        self.project_settings.poll(ctx);
        self.storage_page.poll(ctx);
        if let Some(why) = self.undo.poll(ctx) {
            self.warn(why);
        }
        for why in self.keep_now.poll(ctx).into_iter().chain(self.example_data.poll(ctx)) {
            self.warn(why);
        }
        for why in self.starts.poll(ctx) {
            self.warn(why);
        }
        self.terminals.poll(ctx);
        self.sharing.panel.poll(ctx);
        let tabbed = self.tabs.poll(ctx);
        let recovered = self.recoverer.as_mut().map_or_else(Vec::new, |recoverer| {
            recoverer.poll(ctx);
            recoverer.take_notices()
        });
        self.last_run.poll(ctx);
        self.poll_module_calls(ctx);
        let linked = self.links.poll(ctx, |id| self.tabs.is_elsewhere(id));
        let linked = linked.into_iter().chain(self.tile_picture.poll(ctx));
        let notices = self
            .keeper
            .take_notices()
            .into_iter()
            .chain(self.files.take_notices())
            .chain(self.projects.take_notices())
            .chain(self.last_run.take_notices());
        notices.chain(tabbed).chain(recovered).chain(linked).chain(self.tiler.poll()).collect()
    }

    /// The page shown; the first until one is picked.
    pub(crate) fn page(&self) -> Page {
        self.shell.chrome().place().and_then(Page::of).unwrap_or(Page::Timeline)
    }

    /// Show `page`.
    pub(crate) fn show_page(&mut self, page: Page) {
        self.shell.chrome_mut().pick_place(page.key());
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

    /// The tiles that were on the screen as the window was drawn last, once.
    pub(crate) fn take_drawn(&mut self) -> Vec<scene::Tile> {
        core::mem::take(&mut self.drawn)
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
        crate::sharing::cursors(ui.ctx(), settings);
        let shown = self.page();
        for page in Page::ALL {
            self.shell.actions_mut().set_checked(page.action_id(), page == shown);
        }
        self.keep_anchor(ui.ctx());
        self.follow_demo(ui.ctx());
        self.enable_actions();
        self.undo.check(ui.ctx(), &mut self.shell);
        self.keep_now.check(ui.ctx(), &mut self.shell);
        self.agents.check(&mut self.shell);
        let demo = self.tabs.current().filter(|&id| sw_timeline_ui::demo_plays_over(ui.ctx(), id));
        self.tabs.set_stand_in(demo.map(|id| (id, sw_timeline_ui::DEMO_NAME)));
        self.tabs.set_demos(self.commands.tour_demos());
        let goes_on = self.follow_starter(ui.ctx()).into_iter().chain(self.follow_terminal(ui.ctx()));
        let goes_on: Vec<Asked> = goes_on.collect();
        let out = self.show(ui, settings, waits);
        sw_timeline_ui::settle_app_bar(ui.ctx());
        self.settle_inspector(ui.ctx());
        self.drawn = scene::drawn(ui.ctx(), &self.commands, &self.shell);
        // a project window's tiles look for their projects as it draws
        self.close_outlived();
        self.agents.show(ui.ctx(), self.shell.chrome().scope());
        self.undo.show_history(ui.ctx(), self.shell.chrome().scope());
        self.follow_bar(&out.bottom);
        #[cfg(not(target_arch = "wasm32"))]
        self.follow_update_offer(ui.ctx(), &out.bottom);
        let closes = self.follow_fired(ui.ctx(), &out.fired);
        self.follow_importer(&out);
        self.take_dbc_drops(ui.ctx());
        self.take_model_drops(ui.ctx());
        self.take_drops(ui.ctx());
        self.follow_dbc(ui.ctx());
        let mut asked = self.follow_tabs(ui.ctx(), &out.documents);
        asked.extend(closes);
        asked.extend(out.bottom.action.as_deref().and_then(edit::clears).map(Asked::Clear));
        asked.extend(goes_on);
        for file in self.files.take_reports() {
            crate::report::open_file(ui.ctx(), file);
        }
        self.follow_data(ui.ctx());
        self.follow_models(ui.ctx());
        self.keeper.ask_ui(ui.ctx());
        self.files.dialog_ui(ui.ctx());
        self.projects.dialog_ui(ui.ctx());
        asked.extend(self.follow_links(ui.ctx()));
        self.module_calls.dialog_ui(ui.ctx());
        sw_panels::notice::show(ui.ctx());
        sw_timeline_ui::glide_to_runs(ui.ctx(), &self.files.take_imported());
        let connect = self.follow_start(ui.ctx());
        let devices = self.follow_record(ui.ctx());
        self.follow_wish(ui.ctx());
        self.follow_module_calls(ui.ctx());
        let port = out.palette_picked.as_ref().filter(|picked| picked.group == TERMINALS_GROUP);
        self.note_terminal(ui.ctx(), port.map(|picked| picked.id.as_str()));
        if let Some(page) = picked(&out).or(connect).or(devices) {
            self.show_page(page);
            // This frame's centre still shows the page left.
            ui.ctx().request_repaint();
        }
        (out, asked)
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
        self.follow_importers();
        self.follow_module_menu();
        for (id, why) in [
            (sw_session_ui::OPEN_FOLDER, self.projects.folder_blocked()),
            (sw_session_ui::OPEN, self.files.blocked(PickKind::Project)),
            (sw_session_ui::IMPORT_ANY, self.files.blocked(PickKind::Any)),
            (sw_session_ui::IMPORT_AUDIO, self.files.blocked(PickKind::Audio)),
            (sw_session_ui::IMPORT_DATA, self.files.blocked(PickKind::Data)),
            (sw_session_ui::IMPORT_MODEL, self.files.blocked(PickKind::Model)),
            (sw_session_ui::IMPORT_PCAP, self.files.blocked(PickKind::Packets)),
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
        let keeper = &mut self.keeper;
        let (panel, commands) = (&mut self.record, &self.commands);
        let recording = settings.values().record;
        let (starter, inspector) = (&mut self.starter, &mut self.inspector);
        let guests = self.sharing.item();
        let share = &mut self.sharing.panel;
        let (project_settings, storage_page) = (&mut self.project_settings, &mut self.storage_page);
        let pressed = Cell::new(false);
        let places = pages::places(|key| self.shell.is_page_empty(key));
        let timeline = sw_timeline_ui::app_bar(ui.ctx());
        sw_areas_ui::tools::tell(ui.ctx(), self.shell.actions_mut(), sw_timeline_ui::has_timeline(ui.ctx()));
        let ctx = ui.ctx().clone();
        let details = sw_panels::inspected::begin(&ctx, self.shell.chrome().scope());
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
                if tool == SHARE_TOOL {
                    share.ui(ui, settings.values().share());
                }
            })
            .right(sw_inspector_ui::INSPECTOR_TITLE, |ui| inspector.ui(ui, details.as_ref()))
            .settings(|s| {
                project_settings.declare_all(&ctx, s, settings);
                storage_page.declare(s);
            })
            .palette_group(PAGES_GROUP, '@', pages::palette())
            .palette_group(sw_session_ui::IMPORTERS_GROUP, '+', self.files.importer_items())
            .palette_group(TERMINALS_GROUP, '$', self.terminals.palette());
        // the first of the bar's left, on every page
        let transport = sw_timeline_ui::transport(ui.ctx(), record::key(commands, record_open));
        let slots = slots
            .bottom_left(record::item(&transport))
            .bottom_content(record::TRANSPORT, |ui| pressed.set(transport.ui(ui)));
        // a bar too narrow for all folds everything but the films: the button that stops one stays in reach
        let slots = match self.films.as_mut() {
            Some(films) => films.chips(slots, ui.ctx()),
            None => slots,
        };
        let slots = with_open_cameras(slots, &mut self.open_cameras, ui.ctx());
        let slots = with_timeline_bar(slots, timeline, ui.ctx());
        let slots = storage
            .into_iter()
            .chain(record::traffic_item(commands))
            .chain(edit::waiting_item(waits))
            .chain(guests)
            .chain(edit::writing_item(&commands.track_writers()))
            .chain(crate::drawing::item(&ctx))
            .fold(slots, Slots::bottom_right);
        let asked = self.files.bar_items().into_iter().chain(self.dbc.bar_items(commands.focused()));
        let slots = asked.fold(slots, Slots::bottom_left);
        let slots = match place {
            Some((id, item)) => with_bottom_item(slots, Some(item), id, |ui| keeper.place_ui(ui)),
            None => slots,
        };
        let slots = with_earlier_runs(slots, &mut self.last_run, self.recoverer.as_mut());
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
}

/// `slots` with `item`'s bottom bar entry and `content` under `id`, once there is an `item`; `slots` as they are
/// otherwise.
fn with_bottom_item<'a>(slots: Slots<'a>, item: Option<Item>, id: &'static str, content: impl FnMut(&mut egui::Ui) + 'a) -> Slots<'a> {
    match item {
        Some(item) => slots.bottom_left(item).bottom_content(id, content),
        None => slots,
    }
}

/// `slots` with the cameras that are open and the button that closes each (CAM-4), on every page.
fn with_open_cameras<'a>(slots: Slots<'a>, cameras: &'a mut OpenCameras, ctx: &egui::Context) -> Slots<'a> {
    let item = cameras.poll(ctx).map(|width| Item::slot(OPEN_CAMERAS, "Open cameras", width).pinned(width));
    with_bottom_item(slots, item, OPEN_CAMERAS, move |ui| cameras.ui(ui))
}

/// `slots` with what earlier runs left to read and to open: how the last one ended, and the untitled projects.
fn with_earlier_runs<'a>(slots: Slots<'a>, last_run: &'a mut LastRun, recoverer: Option<&'a mut Recoverer>) -> Slots<'a> {
    let item = last_run.item();
    let slots = with_bottom_item(slots, item, sw_session_ui::LAST_RUN, move |ui| last_run.ui(ui));
    let Some(recoverer) = recoverer else { return slots };
    let item = recoverer.item();
    with_bottom_item(slots, item, sw_session_ui::UNTITLED, move |ui| recoverer.ui(ui))
}

/// Puts the window's drawing tools at the right of the bottom bar, on every page (PLAT-79), and beside them the parts of the
/// only timeline shown, `bar`: its selection's chip and width, its readout at the left.
fn with_timeline_bar<'a>(slots: Slots<'a>, bar: Option<sw_timeline_ui::AppBar>, ctx: &egui::Context) -> Slots<'a> {
    let tools = sw_timeline_ui::window_tools(ctx);
    let item = Item::slot(WINDOW_TOOLS, "Drawing tools", tools.width(ctx)).flush();
    let slots = slots.bottom_right(item).bottom_content(WINDOW_TOOLS, move |ui| tools.ui(ui));
    let slots = films::with_tool(slots, ctx);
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
