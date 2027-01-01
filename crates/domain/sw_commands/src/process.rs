//! The state of the process, which every area of the API works on (PLAT-8): the actors and the gate's bindings, the
//! devices, the hub and the roles, the UART lines, the layouts, and the sessions, one per open project.
//!
//! A person's call acts on the session its connection is bound to ([sw_session_host::sessions]), an agent's or a
//! script's in the project it names, else in its program's default one ([crate::working]). A change of the process (devices,
//! roles, sources, layouts, actors, grants, approvals) reaches every session's feed.

use crate::gate::Bindings;
use crate::limits::Limits;
use crate::state::{Common, Counts, Session, Stays};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, Weak};
use sw_actors::{Actors, Connection, Moved};
use sw_analyses_api::AnalysisPresetOwned;
use sw_api_types::SessionId;
use sw_describe::Describers;
use sw_devices::HubPort;
use sw_layout_commands::layouts::{Arranger, Files};
use sw_layouts::Current;
use sw_recording::hub::Bench;
use sw_recording::lines::Lines;
use sw_session_api::ChangeKind;
use sw_session_host::ProjectSettings;
use sw_session_host::lock::locked;
use sw_session_host::mounts::Devices;
use sw_session_host::recorders::Recorders;
use sw_session_host::sessions::Sessions;
use sw_session_host::{Clock, Tasks};

/// What [Commands](crate::Commands), the [Gate](crate::Gate) and the mounted devices share.
pub struct Process {
    pub(crate) actors: Arc<Actors>,
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) tasks: Arc<dyn Tasks>,
    /// The record of the process, from which each session's is made.
    pub(crate) record: [u8; 16],
    pub(crate) counts: Arc<Counts>,
    /// How much each session keeps in RAM, and when it moves to disk ([crate::memory]).
    pub(crate) limits: Arc<Mutex<Limits>>,
    /// How the items of each type the app knows are told as text (AI-20).
    pub(crate) describers: Arc<Describers>,
    /// What a save keeps of the analyses' results, in each session (TL-230).
    pub(crate) analysis: Arc<Mutex<sw_settings::AnalysisSettings>>,
    /// The program's settings of an export, below a project's own (FILE-15).
    pub(crate) exports: Mutex<sw_settings::ExportsSettings>,
    /// The app's settings, with a project's on top in its own session (DATA-1).
    pub(crate) settings: Arc<Mutex<ProjectSettings>>,
    /// Before which acts on data an agent asks, from the app's settings (DATA-9).
    pub(crate) data_rules: Mutex<sw_actors::DataRules>,
    /// The modules that write files.
    pub(crate) export_modules: Arc<sw_export_programs::ExportModules>,
    /// What tells the space left on the disk of a project (REC-1).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) free_space: Arc<crate::disk::FreeSpace>,
    /// What `session.data` keeps for the process (DATA-1).
    pub(crate) desk: sw_data_commands::Desk<Session>,
    /// The charts being made (AI-43).
    pub(crate) charts: sw_session_host::at_once::AtOnce,
    /// The version of the app that exported files name.
    pub(crate) app_version: Mutex<String>,
    /// A person asked for a project of a newer build since the window last looked: it offers the newer release.
    pub(crate) newer_refused: std::sync::atomic::AtomicBool,
    sessions: Mutex<Sessions<Session>>,
    /// The folders the untitled project of a new session goes in; none for sessions in memory.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) folders: Mutex<Option<sw_paths::Folders>>,
    /// The file of the serial ports' settings (UART-6); none for sessions in memory.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) terminals: Mutex<Option<std::path::PathBuf>>,
    /// The spilled untitled projects left in the untitled folder at start, offered back by `session.untitled`
    /// (PLAT-20).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) recoverable: Mutex<Vec<crate::recovery::Recoverable>>,
    /// The files of the page the process runs in, once the page gave them (PLAT-6).
    pub(crate) page_files: Mutex<Option<Arc<dyn crate::ports::page_files::PageFiles>>>,
    /// The streams each session records.
    pub(crate) recorders: Mutex<Recorders>,
    pub(crate) layout: Mutex<Current>,
    pub(crate) files: Mutex<Option<Arc<Files>>>,
    /// The app shell a layout arranges, once the app gave one.
    pub(crate) arranger: Mutex<Option<Arc<dyn Arranger>>>,
    /// The app's updater, once it gave one (PLAT-48).
    pub(crate) updater: Mutex<Option<Arc<dyn crate::ports::updates::Updater>>>,
    /// What shares projects by link, once the app gave it (SHR-1).
    pub(crate) sharer: Mutex<Option<Arc<dyn crate::ports::share::Sharer>>>,
    /// The firmware updates of the devices, and the app's updater (DEV-4).
    pub(crate) firmware: Arc<sw_dfu::Desk>,
    /// The scripts of the sessions and their runs (SCR-1).
    pub(crate) scripts: Arc<sw_scripts::Scripting>,
    /// How the scripts tied to places of the timeline go (SCR-13).
    pub(crate) script_track: sw_script_track::Tracks,
    /// The notices of scripts and agents that no window showed yet (SCR-13).
    pub(crate) notices: crate::notify::Notices,
    /// The start page of this PC, as the commands and the window share it (SCR-13).
    pub(crate) start_desk: sw_script_track::StartDesk,
    /// The scripts that show the items of tracks (SCR-12).
    pub(crate) looks: sw_looks::Looks,
    /// The lanes chosen for split tracks, for the timelines that are open (TL-381).
    pub(crate) splits: sw_lane_split::Made<sw_api_types::SessionId>,
    /// The filters of the lanes at work (TL-380).
    pub(crate) lane_filters: sw_lane_filter::LaneFilters,
    /// What the app takes pictures and makes films with, and the films being made (AI-33, PLAT-82).
    pub(crate) studio: sw_pictures::Studio,
    /// What the person drew around (PLAT-79).
    pub(crate) areas: Arc<Mutex<sw_areas::Areas>>,
    /// The app that shows the report window, once it said so (PLAT-80).
    pub(crate) report_desk: Mutex<Option<Arc<dyn crate::ports::reports::ReportDesk>>>,
    /// The reports filled in, and what became of them.
    pub(crate) drafts: Mutex<crate::reports::Drafts>,
    pub(crate) devices: Devices,
    /// The WireWeaver hub, once the app gave one.
    pub(crate) hub: Mutex<Option<Arc<dyn HubPort>>>,
    /// The demo's pretend dongle, held by the demo sessions (PLAT-10).
    pub(crate) demo: Mutex<Option<Weak<Stays>>>,
    /// The roles, the project's labels of devices, and the devices last found.
    pub(crate) roles: Mutex<Bench>,
    pub(crate) bindings: Mutex<Bindings>,
    /// The files that calls of agents on another PC may read (AI-32).
    pub(crate) far_reads: Mutex<crate::far_reads::Leaves>,
    /// The line each UART port was last set to.
    pub(crate) lines: Arc<Lines>,
    /// What is remembered of each device over restarts and projects (REC-22).
    pub(crate) keeper: sw_recording::keeper::Keeper,
    /// What the inputs keep beside their devices (REC-15, REC-19).
    pub(crate) inputs: sw_recording::sources::Inputs,
    /// The named presets of the analyses' settings, from the app's settings (TL-15).
    pub(crate) analysis_presets: Mutex<Vec<AnalysisPresetOwned>>,
    /// Finds the API snapshots a rate's filter needs (TL-17), once the app gave it.
    pub(crate) snapshots: Arc<Mutex<Option<&'static ww_snapshots::Resolver>>>,
    /// The definitions of the types the app knows by itself (PLAT-77), once the app gave them.
    pub(crate) known_types: Mutex<Option<&'static ww_snapshots::Set>>,
    /// How the sessions group their runs into tapes, and how many may be open at once.
    pub(crate) tape_settings: Mutex<sw_settings::SessionSettings>,
    /// The logic analyzers that take a capture (LA-1).
    pub(crate) analyzers: sw_logic_commands::InUse,
    /// The decoders attached to the sources of the sessions (DEC-1).
    pub(crate) decoders: Arc<sw_attach::Decoders>,
    /// The window's tabs, one per session (PLAT-8).
    pub(crate) tabs: Mutex<crate::tabs::Tabs>,
    /// What the layouts set as a text took the place of (PLAT-9).
    pub(crate) layout_texts: Mutex<sw_layout_commands::text::LayoutTexts>,
    /// The open XY views, which commands change the look of (TL-262).
    pub(crate) xy_views: Mutex<sw_layout_commands::xy::XyViews>,
    /// The small lanes of the open panels (TL-379).
    pub(crate) panel_lanes: Mutex<sw_layout_commands::panel_lanes::PanelLanes>,
    /// The open chart tiles, and what commands want of them (TL-375).
    pub(crate) chart_board: sw_chart_board::Board,
    /// What the Packets panels that are about to open show (NET-7).
    pub(crate) packet_panels: sw_net::Panels,
    /// The captures of this PC's live traffic (NET-8).
    pub(crate) traffic: sw_traffic::Traffic,
    /// The cameras of this PC (CAM-4).
    pub(crate) cameras: Arc<sw_camera_in::Cameras>,
    /// Where the pictures of a camera's frames come from (CAM-2).
    pub(crate) camera_pictures: sw_camera::PictureSource,
    /// The open charts of tables (DATA-21).
    pub(crate) table_board: Arc<sw_chart_board::Board<sw_chart_board::TableSpec>>,
    /// The programs that run in tiles (AI-25).
    pub(crate) agents: sw_agent::Agents,
    /// The tile each connection of such a program comes from (AI-27).
    pub(crate) seats: Mutex<crate::seats::Seats>,
    /// The default project of each agent and script ([crate::working]).
    pub(crate) works: Mutex<crate::working::Works>,
    /// Where the widgets just opened go, and those to bring to the front (AI-28).
    pub(crate) places: Mutex<sw_layout_commands::places::Places>,
    /// What the app's windows tell of their tiles, and the agents' arrangements to undo (AI-28).
    pub(crate) tiling: Mutex<sw_tiling::Tiling>,
    /// The links given out in each session (AI-28).
    pub(crate) links: Mutex<sw_links::Links>,
}

/// The desk of the data commands: a browser opens no files and has no disk.
fn data_desk() -> sw_data_commands::Desk<Session> {
    #[cfg(not(target_arch = "wasm32"))]
    return sw_data_commands::Desk::new(Arc::new(crate::recent::open), Arc::new(crate::disk::available));
    #[cfg(target_arch = "wasm32")]
    return sw_data_commands::Desk::new();
}

impl Process {
    /// The process over `actors`, its changes told on `clock` and numbered by `record`, with `first` as session 1.
    pub(crate) fn new(common: &Common, record: [u8; 16], first: Session) -> Arc<Self> {
        let process = Arc::new(Self::fresh(common, record, first));
        process.follow_actors();
        process
    }

    /// The process before it follows its actors.
    fn fresh(common: &Common, record: [u8; 16], first: Session) -> Self {
        let chart_board = sw_chart_board::Board::default();
        Self {
            actors: common.actors.clone(),
            clock: common.clock.clone(),
            tasks: common.tasks.clone(),
            record,
            counts: common.counts.clone(),
            limits: common.limits.clone(),
            describers: common.describers.clone(),
            analysis: common.analysis.clone(),
            exports: Mutex::default(),
            settings: common.settings.clone(),
            data_rules: Mutex::default(),
            export_modules: common.export_modules.clone(),
            #[cfg(not(target_arch = "wasm32"))]
            free_space: common.free_space.clone(),
            desk: data_desk(),
            charts: sw_session_host::at_once::AtOnce::default(),
            app_version: Mutex::new(env!("CARGO_PKG_VERSION").to_owned()),
            newer_refused: Default::default(),
            sessions: Mutex::new(Sessions::new(first.id, Arc::new(first))),
            #[cfg(not(target_arch = "wasm32"))]
            folders: Mutex::default(),
            #[cfg(not(target_arch = "wasm32"))]
            terminals: Mutex::default(),
            #[cfg(not(target_arch = "wasm32"))]
            recoverable: Mutex::default(),
            page_files: Mutex::default(),
            recorders: Mutex::default(),
            layout: Mutex::default(),
            files: Mutex::default(),
            arranger: Mutex::default(),
            updater: Mutex::default(),
            sharer: Mutex::default(),
            firmware: Arc::default(),
            scripts: common.scripts.clone(),
            script_track: sw_script_track::Tracks::default(),
            notices: crate::notify::Notices::default(),
            start_desk: sw_script_track::StartDesk::default(),
            looks: sw_looks::Looks::default(),
            splits: sw_lane_split::Made::default(),
            lane_filters: sw_lane_filter::LaneFilters::default(),
            studio: sw_pictures::Studio::default(),
            areas: Arc::default(),
            report_desk: Mutex::default(),
            drafts: Mutex::default(),
            devices: Devices::default(),
            hub: Mutex::default(),
            demo: Mutex::default(),
            roles: Mutex::default(),
            bindings: Mutex::new(Bindings::default()),
            far_reads: Mutex::default(),
            lines: Arc::default(),
            keeper: sw_recording::keeper::Keeper::new(common.tasks.clone()),
            inputs: sw_recording::sources::Inputs::default(),
            analysis_presets: Mutex::default(),
            snapshots: common.snapshots.clone(),
            known_types: Mutex::default(),
            tape_settings: Mutex::default(),
            analyzers: sw_logic_commands::InUse::default(),
            decoders: Arc::default(),
            tabs: Mutex::default(),
            layout_texts: Mutex::default(),
            xy_views: Mutex::default(),
            panel_lanes: Mutex::default(),
            table_board: Arc::new(chart_board.beside()),
            chart_board,
            packet_panels: sw_net::Panels::default(),
            traffic: sw_traffic::Traffic::default(),
            cameras: Arc::default(),
            camera_pictures: sw_camera::PictureSource::default(),
            agents: sw_agent::Agents::default(),
            seats: Mutex::default(),
            works: Mutex::default(),
            places: Mutex::default(),
            tiling: Mutex::default(),
            links: Mutex::default(),
        }
    }

    /// What a session of the process shares with it.
    pub(crate) fn common(&self) -> Common {
        Common {
            actors: self.actors.clone(),
            clock: self.clock.clone(),
            tasks: self.tasks.clone(),
            counts: self.counts.clone(),
            limits: self.limits.clone(),
            describers: self.describers.clone(),
            analysis: self.analysis.clone(),
            settings: self.settings.clone(),
            snapshots: self.snapshots.clone(),
            scripts: self.scripts.clone(),
            export_modules: self.export_modules.clone(),
            #[cfg(not(target_arch = "wasm32"))]
            free_space: self.free_space.clone(),
        }
    }

    /// The decoders of the items of every type the app knows.
    pub(crate) fn item_decoders(&self) -> sw_reader::Decoders {
        sw_reader::decoders(&self.describers, *locked(&self.known_types))
    }

    /// Notes from now on what changes of the actors, and gives each connection that arrives its project.
    fn follow_actors(self: &Arc<Self>) {
        let process = Arc::downgrade(self);
        self.actors.follow(Arc::new(move |moved| {
            let Some(process) = process.upgrade() else { return };
            if matches!(moved, Moved::Actors) {
                process.follow_connections();
            }
            process.note(match moved {
                Moved::Actors => ChangeKind::Actors,
                Moved::Grants => ChangeKind::Grants,
                Moved::Approval(approval) => ChangeKind::Approval(approval),
            });
        }));
        self.follow_connections();
    }

    /// Gives the connections the actors are on that have no project yet one, and forgets those that left.
    ///
    /// Each list is read under the lock it is used in: an older one would forget a connection that arrived meanwhile.
    /// The actors never call back while they hold their own lock.
    fn follow_connections(&self) {
        self.with_sessions(|sessions| sessions.follow(&self.actors.connections()));
        let mut seats = locked(&self.seats);
        seats.follow(&self.actors.connections());
        drop(seats);
        self.follow_works();
        locked(&self.tabs).follow(&self.actors.connections());
        self.end_scripts();
        self.desk.tries.end_those(|actor| !self.actors.goes_on(actor));
        sw_recording::can_timers::forget_ended(self);
        self.follow_presence();
        sw_pictures::follow_connections(self);
    }

    /// Ends the scripts that may do no more, since they or their agent were stopped or the agent left: each switches
    /// off what it switched on before it ends.
    pub(crate) fn end_scripts(&self) {
        self.scripts.runs.stop_those_of(&self.actors.scripts_to_end());
    }

    /// Takes the actors that left out of every session's view, tells the callers that follow the presence there, and
    /// ends the runs of tracks those actors made (SCR-1).
    fn follow_presence(&self) {
        for session in self.sessions() {
            let connected: Vec<_> = self.actors.list().iter().map(|actor| actor.id).collect();
            let (moved, is_left) = {
                let mut view = session.view();
                let before = view.following();
                (view.keep_present(&connected), before != view.following())
            };
            if is_left {
                sw_layout_commands::tour::follow_changed(&*session);
            } else if moved {
                session.publish_presence();
            }
            crate::made::end_left(&session);
            sw_data_commands::tables::end_left(self, &*session);
        }
    }

    /// Notes a call of `connection` on session `id` that does more than read: the project is then no other caller's own.
    pub(crate) fn acted(&self, connection: Connection, id: SessionId) {
        let session = self.with_sessions(|sessions| sessions.get(id).cloned());
        if let Some(session) = session.filter(|session| !session.is_own_of(self.actors.arrival(connection))) {
            session.set_maker(None);
        }
    }

    /// The session the window on `connection`, one of the person's, shows.
    pub(crate) fn window_session(&self, connection: Connection) -> Arc<Session> {
        locked(&self.sessions).of(connection).clone()
    }

    /// The session the window shows: the one the person last attached to, made or opened.
    pub(crate) fn focused(&self) -> Arc<Session> {
        locked(&self.sessions).focused().clone()
    }

    /// The open sessions, oldest first.
    pub(crate) fn sessions(&self) -> Vec<Arc<Session>> {
        locked(&self.sessions).all().into_iter().map(|(_, session)| session).collect()
    }

    /// Whether a capture of any open session records.
    pub(crate) fn records(&self) -> bool {
        self.sessions().iter().any(|session| session.recording().load(Ordering::Acquire))
    }

    /// Notes that `what` of the process changed, in the feed of every session.
    pub(crate) fn note(&self, what: ChangeKind) {
        for session in self.sessions() {
            session.note(what);
        }
    }

    /// Runs `with` on the registry of the sessions.
    pub(crate) fn with_sessions<T>(&self, with: impl FnOnce(&mut Sessions<Session>) -> T) -> T {
        with(&mut locked(&self.sessions))
    }

    /// Shows session `id` in the person's window on `connection`, which moves the focus there. The session it leaves
    /// closes when it holds nothing and is not one of the person's tabs. `None` for a session not open.
    pub(crate) fn attach(&self, connection: Connection, id: SessionId) -> Option<()> {
        let (left, focus_moved) = {
            let mut sessions = locked(&self.sessions);
            let (left, focused) = (sessions.id_of(connection), sessions.focused_id());
            sessions.bind(connection, id, true)?;
            (left, sessions.focused_id() != focused)
        };
        if focus_moved || left != id {
            self.counts.shown.fetch_add(1, Ordering::Release);
        }
        if left != id {
            if let Some(session) = self.with_sessions(|sessions| sessions.get(left).cloned()) {
                session.feed.wake();
            }
            self.close_if_unused(left);
        }
        Some(())
    }

    /// Whether `connection` is one of the person's.
    pub(crate) fn is_person(&self, connection: Connection) -> bool {
        sw_calls::is_person(&self.actors, connection)
    }

    /// Whether `connection` keeps the session it is bound to open while that holds nothing: a tab or a window of the
    /// person does, a panel that asks its own questions (`asking`) does not, as it shows no session.
    fn keeps_open(&self, connection: Connection) -> bool {
        self.is_person(connection) && !self.actors.asks_on(connection)
    }

    /// Closes session `id` when it holds nothing, is not focused, no tab or window of the person is bound to it, it has
    /// no script and it is no default of an agent in a tile.
    pub(crate) fn close_if_unused(&self, id: SessionId) {
        let held = || self.open_project(id).is_some_and(|(key, _)| locked(&self.works).holds(key));
        if self.scripts.holds(id) || held() {
            return;
        }
        // Read before the lock: the actors take their own.
        let keeping: Vec<Connection> = self.actors.connections().into_iter().filter(|connection| self.keeps_open(*connection)).collect();
        let keeps = |connection| keeping.contains(&connection);
        let unused = |sessions: &Sessions<Session>| sessions.unused(id, keeps);
        let Some(session) = self.with_sessions(|sessions| unused(sessions).then(|| sessions.get(id).cloned()).flatten()) else {
            return;
        };
        if !session.pristine() {
            return;
        }
        let removed = self.with_sessions(|sessions| if unused(sessions) { sessions.remove(id) } else { None });
        // The session drops here, outside the lock, and removes its scratch folder.
        if removed.is_some() {
            self.end_project(&session);
        }
        drop((session, removed));
    }

    /// Where a script's output goes that is no longer kept in memory (SCR-1); `None` for sessions in memory.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn script_output(&self) -> Option<std::path::PathBuf> {
        locked(&self.folders).as_ref().map(sw_paths::Folders::script_output)
    }

    /// The web keeps no files.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn script_output(&self) -> Option<std::path::PathBuf> {
        None
    }

    /// The spilled untitled projects left in the untitled folder at start, still not opened or discarded (PLAT-20).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn recoverable(&self) -> Vec<crate::recovery::Recoverable> {
        locked(&self.recoverable).clone()
    }

    /// Takes the recoverable untitled project at `path` out of the list and gives it, once it is opened or
    /// discarded; `None` when `path` is not one of them.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn take_recoverable(&self, path: &std::path::Path) -> Option<crate::recovery::Recoverable> {
        let mut recoverable = locked(&self.recoverable);
        let at = recoverable.iter().position(|found| found.path == path)?;
        Some(recoverable.remove(at))
    }

    /// Takes session `id` out, whose project ended ([Self::end_project]), unless it is the only one; the person's windows
    /// on it go to the focused one.
    pub(crate) fn remove(&self, id: SessionId) -> Option<Arc<Session>> {
        if self.with_sessions(|sessions| sessions.get(id).is_some() && !sessions.alone(id)) {
            self.scripts.forget(id);
            self.script_track.forget(id);
        }
        let (removed, focus_moved) = self.with_sessions(|sessions| {
            let focused = sessions.focused_id();
            let removed = sessions.remove(id);
            (removed, sessions.focused_id() != focused)
        });
        // The connections bound to it moved to the focused session.
        if focus_moved || removed.is_some() {
            self.counts.shown.fetch_add(1, Ordering::Release);
        }
        if let Some(session) = &removed {
            locked(&self.settings).use_project(id, Vec::new());
            crate::tabs::end(self, id);
            crate::page_files::forget(self, session);
            self.unshare(id);
            session.feed.wake();
            self.note(ChangeKind::Sessions);
        }
        removed
    }
}
