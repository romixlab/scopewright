//! Implements the command API: checks each call against the caller's policy, dispatches to the domain crates, logs
//! edits per actor.
//!
//! [Commands] implements `sw_api`'s root, [sw_api::Scopewright], and [Gate] decides every call made through it: wrapped
//! as [Served], a call reaches [Commands] only once the gate asked [sw_actors::Actors] and the answer allows it, at
//! once or after a person approved. A device is mounted under its role ([Commands::mount]) and reached as
//! `devices.<role>`; each call on it that acts on hardware lands on the Who track of the caller's session as an act,
//! with the actor, what let it run and how it ended.
//!
//! The process holds the actors, the devices, the roles and the layouts, and one session per open project, at most
//! [sw_session_api::SESSIONS_MAX] (PLAT-8). A call acts on the session its connection is bound to.

mod acting;
mod actors;
mod areas;
mod asked;
mod asking;
mod capture;
mod charts;
mod colour;
mod compare;
#[cfg(feature = "test-support")]
mod counting_updater;
mod data;
mod data_asks;
mod data_entries;
mod data_files;
mod data_import;
mod data_settings;
mod data_shown;
mod data_steps;
mod data_tables;
mod decoders;
mod demo;
mod demo_dongle;
mod describe;
#[cfg(not(target_arch = "wasm32"))]
mod disk;
mod edits;
mod export_programs;
mod extent;
mod extract;
#[cfg(feature = "test-support")]
mod fake_photographer;
#[cfg(feature = "test-support")]
mod fake_report_desk;
#[cfg(feature = "test-support")]
mod fake_tiler;
#[cfg(not(target_arch = "wasm32"))]
mod file;
mod following;
mod gate;
mod held;
#[cfg(not(target_arch = "wasm32"))]
mod joining;
mod layouts;
mod library;
mod link_host;
mod made;
mod marks;
mod memory;
#[cfg(not(target_arch = "wasm32"))]
mod onto;
mod opening;
mod page_files;
mod pictures;
mod places;
mod process;
mod project;
mod quitting;
mod reaching;
mod read_only;
#[cfg(not(target_arch = "wasm32"))]
mod reading;
#[cfg(not(target_arch = "wasm32"))]
mod recent;
mod record_host;
mod recovery;
mod regmaps;
mod renaming;
mod reports;
mod root;
#[cfg(not(target_arch = "wasm32"))]
mod saving;
mod script_demo;
mod script_host;
mod seats;
mod sending;
mod session;
mod settings;
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
mod settled_tasks;
mod similar;
#[cfg(not(target_arch = "wasm32"))]
mod sound;
mod source_names;
mod span;
#[cfg(not(target_arch = "wasm32"))]
mod spilling;
mod standing;
mod state;
mod storing;
mod suggest;
mod tabs;
mod threads_area;
mod tiling;
mod unbuilt;
mod undo_next;
mod updates;
mod view;
mod window;
mod working;
mod xy;

pub use actors::ActorsArea;
pub use areas::AreasArea;
pub use asking::{ASKING_MAX, Asking, AskingError};
pub use capture::CaptureArea;
pub use charts::ChartsHost;
#[cfg(feature = "test-support")]
pub use counting_updater::CountingUpdater;
pub use demo::DEMO_TASK;
#[cfg(feature = "test-support")]
pub use fake_photographer::FakePhotographer;
#[cfg(feature = "test-support")]
pub use fake_report_desk::FakeReportDesk;
pub use gate::{BINDINGS_MAX, Gate};
pub use layouts::{ARRANGEMENT_WAIT_MAX, Arranger, IMPORT_TASK, LayoutsArea};
pub use library::LibraryArea;
pub use memory::Limits;
pub use page_files::{PageFile, PageFiles};
pub use pictures::{Develop, Framed, PICTURE_TASK, PICTURE_WAIT_MAX, Photographer, PictureArea, Wanted};
pub use places::{Anchor, Placement, REVEALS_MAX, Reveal};
pub use project::{EXTENSION, ProjectError};
pub use quitting::Unfinished;
#[cfg(not(target_arch = "wasm32"))]
pub use reading::TASK as READ_TASK;
#[cfg(not(target_arch = "wasm32"))]
pub use recent::show as show_folder;
pub use reports::{ReportAnswer, ReportAsked, ReportDesk, ReportFilled, ReportsArea};
#[cfg(not(target_arch = "wasm32"))]
pub use saving::TASK as SAVE_TASK;
pub use seats::SeatError;
pub use session::{FILE_OPEN_TASK, KEEP_TASK, OPEN_TASK, RECENT_TASK, SessionArea, UNTITLED};
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub use settled_tasks::SettledTasks;
#[cfg(not(target_arch = "wasm32"))]
pub use spilling::TASK as SPILL_TASK;
pub use state::PRESENCE_WATCHERS_MAX;
pub use sw_areas::{AREA_BYTES_MAX, AreaHold, AreaKept, AreaNoRoom, AreaPictures, AreaPixels, AreaShown, ForAgents, ReportPngs};
pub use sw_capture::Tick;
pub use sw_entries::EditTold;
pub use sw_jobs::bursts::PresetLeftOut;
pub use sw_links::{Followed, HandOver, HandOverError, LinkCard};
pub use sw_recording::hub::HubArea;
pub use sw_recording::keeper::Keeper;
pub use sw_recording::waiting::WaitingLane;
pub use sw_scripts::{ScriptDraft, ScriptsEnd, StaysOn};
pub use sw_session::{MarkSpot, MarkerShown, PlayAsk, RunsExtent, markers};
pub use sw_session_host::feed::CHANGE_READERS_MAX;
pub use sw_session_host::mounts::{DEVICES_MAX, KEY_WATCHERS_MAX, MountError};
#[cfg(feature = "test-support")]
pub use sw_tiling::FakeTiler;
pub use sw_tiling::{
    Desk, DeskKey, HANDS_WAIT_MAX, HandsOn, Order, RUN_PAUSE_MAX, RUNS_MAX, TILES_WAIT_MAX, Teller, Terminal, TileHere, TileSeen, Tiler,
    TilesTold, Viewer,
};
pub use unbuilt::{Unbuilt, unbuilt};
pub use undo_next::{NextStep, NextSteps};
pub use updates::{Updater, UpdatesArea, UpdatesReply};
pub use view::ViewArea;
pub use window::{ConnectionError, Holding, WINDOWS_MAX, Window, WindowError};
pub use working::{CallProject, WorkingProject};
pub use xy::{XyViewLink, XyWanted};

use process::Process;
use state::{Common, Session};
use std::collections::BTreeSet;
use std::sync::atomic::Ordering;
use std::sync::{Arc, OnceLock};
use sw_actors::Actors;
use sw_api_types::eventfull_core::AnchorOwned;
use sw_api_types::{ActorId, RunId, SessionId, SessionTime, TargetOwned, TrackId, TrackRef};
use sw_capture::{Captures, SessionClock};
use sw_describe::Describers;
use sw_devices::HubPort;
use sw_session::Tapes;
use sw_session_api::ChangeKind;
use sw_session_host::lock::locked;
use sw_session_host::{Clock, Tasks, host};
use sw_view_api::{ActivityOwned, ViewError};
use wire_weaver::authorize::Authorized;
use wire_weaver::slot::MountBackend;
use ww_self::ApiBundleOwned;

/// The id of the process's first session, which it starts with.
pub const SESSION: SessionId = SessionId(1);

/// The command API as callers reach it: [Commands] behind its [Gate].
pub type Served = Authorized<Commands, Arc<Gate>>;

/// The implementation of the command API: the actors, the devices mounted under their roles, the sessions.
#[derive(Clone)]
pub struct Commands {
    process: Arc<Process>,
    /// The connection this handle calls on and shows the session of: the main window's, else a window's
    /// ([Commands::on]).
    caller: sw_actors::Connection,
    /// The project its reads take, for a handle of one ([Self::of_project]); else the one its window shows.
    project: Option<sw_actors::ProjectKey>,
}

impl Commands {
    /// The command API over `actors`, on `clock`, its background work run by `tasks`, its sessions' tapes in stores in
    /// memory, numbered from `record`, within the default [Limits].
    pub fn new(actors: Arc<Actors>, clock: Arc<dyn Clock>, tasks: Arc<dyn Tasks>, record: [u8; 16]) -> Self {
        Self::within(actors, clock, tasks, record, Limits::default()).expect("the default limits make a store")
    }

    /// [Self::new] within `limits`: without a disk, each session holds at most `limits.memory_max` in RAM.
    ///
    /// # Errors
    ///
    /// [ProjectError] when the first session's store cannot be made, such as for a `memory_max` below eventfull's
    /// least.
    pub fn within(
        actors: Arc<Actors>,
        clock: Arc<dyn Clock>,
        tasks: Arc<dyn Tasks>,
        record: [u8; 16],
        limits: Limits,
    ) -> Result<Self, ProjectError> {
        let captures = memory::store(&limits, record, SessionClock::new(record, clock.wall_zero())).map_err(ProjectError::Store)?;
        let common = Common::new(actors, clock, tasks, limits);
        Ok(Self::starting(&common, Tapes::new(captures, record), record, None))
    }

    /// [Self::new] with the first session's tapes in `captures`, which count the time of the session of `record` on
    /// `clock` ([SessionClock]).
    pub fn with_captures(actors: Arc<Actors>, clock: Arc<dyn Clock>, tasks: Arc<dyn Tasks>, captures: Captures, record: [u8; 16]) -> Self {
        let common = Common::new(actors, clock, tasks, Limits::default());
        Self::starting(&common, Tapes::new(captures, record), record, None)
    }

    /// The command API whose first session has `tapes` and `project`.
    fn starting(common: &Common, tapes: Tapes, record: [u8; 16], project: Option<project::Project>) -> Self {
        let name = ww_api::prelude::MaxLen::new(UNTITLED.to_owned()).expect("the name is short");
        let first = Session::new(common.clone(), (SESSION, name), tapes, record, project);
        first.ensure_colour(&[]);
        let process = Process::new(common, record, first);
        memory::keep(&process.focused());
        Self { process, caller: sw_actors::Connection::LOCAL, project: None }
    }

    /// [Self::within] on files: each session's untitled project in RAM until it spills to a scratch folder of its own
    /// under `folders`' untitled folder, opened and saved as project files, with the saved layouts in `folders` as
    /// [Self::use_folders] keeps them.
    ///
    /// # Errors
    ///
    /// [ProjectError] when the first session's store cannot be made.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn on_files(
        actors: Arc<Actors>,
        clock: Arc<dyn Clock>,
        tasks: Arc<dyn Tasks>,
        folders: sw_paths::Folders,
        record: [u8; 16],
        limits: Limits,
    ) -> Result<Self, ProjectError> {
        let (tapes, project) = project::untitled(&folders, (record, clock.wall_zero()), (&limits, core::convert::identity))?;
        let common = Common::new(actors, clock, tasks, limits);
        let commands = Self::starting(&common, tapes, record, Some(project));
        *locked(&commands.process.folders) = Some(folders.clone());
        *locked(&commands.process.recoverable) = recovery::scan(&folders, limits.untitled_keep);
        commands.use_folders(folders);
        Ok(commands)
    }

    /// Takes new `limits` from the settings: the spill thresholds at once, the RAM limit for the stores made from now
    /// on.
    pub fn set_limits(&self, limits: Limits) {
        *locked(&self.process.limits) = limits;
        for session in self.process.sessions() {
            sw_jobs::bound_unsaved(session.tapes().captures(), limits.memory_max);
            session.nudge.nudge();
        }
    }

    /// The command API behind its gate: every call asks the actors first.
    pub fn served(self) -> Served {
        let gate = Arc::new(Gate::new(self.process.clone()));
        Authorized::new(self, gate).with_api(api())
    }

    /// Mounts `backend` under `role`, in place of what was there: `devices.<role>` reaches it. A role keeps its
    /// index for the life of the process.
    ///
    /// # Errors
    ///
    /// [MountError] for a role that isn't one, and past [DEVICES_MAX] roles.
    pub fn mount(&self, role: &str, backend: Arc<dyn MountBackend>) -> Result<u32, MountError> {
        let backend = acting::around(backend, &self.process, role, None);
        let mounted = self.process.devices.mount(role, backend);
        sw_recording::sources::follow(&self.process);
        self.process.note(ChangeKind::Devices);
        mounted
    }

    /// Reaches the WireWeaver hub through `port`: `hub` commands list its devices and connect them under roles. Each
    /// device gets its role as it arrives.
    pub fn use_hub(&self, port: Arc<dyn HubPort>) {
        let process = Arc::downgrade(&self.process);
        port.follow(Arc::new(move |found| {
            let Some(process) = process.upgrade() else { return };
            let Some(found) = found else {
                return sw_recording::hub::lost(&*process);
            };
            if let Err(error) = sw_recording::hub::arrange(&process, found) {
                marks::not_mounted(&error);
            }
        }));
        *locked(&self.process.hub) = Some(port);
    }

    /// Takes the device under `role` out; its index stays the role's.
    pub fn unmount(&self, role: &str) {
        if self.process.devices.unmount(role) {
            self.process.note(ChangeKind::Devices);
        }
    }

    /// The actors the gate asks.
    pub fn actors(&self) -> &Arc<Actors> {
        &self.process.actors
    }

    /// The clock the sessions run on.
    pub fn clock(&self) -> &Arc<dyn Clock> {
        &self.process.clock
    }

    /// Runs `work`, called `name`, on the session's pool for work that blocks, never on a thread that serves calls nor
    /// the UI's: a view's computation over a track, such as a span's spectrum (TL-291). Ready with its answer.
    ///
    /// # Errors
    ///
    /// When the work cannot be started, or ends without an answer because it panicked.
    pub async fn blocking<T: Send + 'static>(
        &self,
        name: &str,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, wire_weaver::call::Error> {
        host::blocking(&*self.process.tasks, name, work).await
    }

    /// Where work that blocks runs, for a widget that reads the shown project's store itself.
    pub fn tasks(&self) -> Arc<dyn Tasks> {
        Arc::clone(&self.process.tasks)
    }

    /// The sessions' time now, on their clock.
    pub fn now(&self) -> SessionTime {
        self.process.clock.now()
    }

    /// What `view.play_stretch` or `view.jump_stretch` just asked of the shown session's timeline, once: the timeline
    /// that leads takes it each frame.
    pub fn take_play(&self) -> Option<PlayAsk> {
        self.shown().view().take_play(self.now())
    }

    /// The tracks of the shown session whose sound the timeline leaves out as it plays (`view.silence`).
    pub fn silenced(&self) -> BTreeSet<TrackId> {
        self.shown().view().silenced().iter().map(|track| track.track).collect()
    }

    /// The session this handle's caller is bound to: the one the person last attached to, made or opened in its window.
    pub fn focused(&self) -> SessionId {
        self.shown().id
    }

    /// The track of `actor`'s lane on the Who track of the newest run it acted on, in the session shown.
    pub fn who_lane(&self, actor: ActorId) -> Option<TrackId> {
        let session = self.shown();
        let tapes = session.tapes();
        let runs = tapes.list().iter().flat_map(sw_session::Tape::runs);
        let lanes = runs.filter_map(|run| Some((run.start(), run.who()?.lane(actor)?)));
        lanes.max_by_key(|(start, _)| *start).map(|(_, lane)| lane)
    }

    /// The targets of the command API that the shown project's `anchors` are, in order; `None` for one it has none
    /// for. The timeline's commentary lane names what it comments on so.
    pub fn targets_of(&self, anchors: &[AnchorOwned]) -> Vec<Option<TargetOwned>> {
        self.shown().tapes().targets_of(anchors)
    }

    /// The name of the file run `run` of the shown session read; `None` for a run no file made (FILE-4). The
    /// timeline names a lane's runs so when files share its track.
    pub fn file_of(&self, run: RunId) -> Option<String> {
        let session = self.shown();
        let tapes = session.tapes();
        Some(tapes.run(run)?.1.file()?.to_owned())
    }

    /// Where run `run` of the shown session starts, one still written too; `None` for a run it does not list.
    pub fn run_start(&self, run: RunId) -> Option<SessionTime> {
        Some(self.shown().tapes().run(run)?.1.start())
    }

    /// What dates run `run` of the shown session: where it stands is when it happened; `None` for an undated run, or
    /// one it does not list (FILE-13). A lane's info window says so.
    pub fn run_date(&self, run: RunId) -> Option<sw_session_api::RunDate> {
        let session = self.shown();
        let tapes = session.tapes();
        session::run_date(tapes.run(run)?.1, tapes.captures().session().wall_zero())
    }

    /// Why `track` of the shown session does not record at `at`, as a sentence; `None` while it records and where the
    /// session does not know.
    pub fn why_stopped(&self, track: TrackRef, at: SessionTime) -> Option<&'static str> {
        self.shown().tapes().why_stopped(track, at).map(sw_session::Stopped::text)
    }

    /// The source `track` of the shown session waits for while it records, such as `pw0 · uart[0].received`.
    pub fn waits_for(&self, track: TrackRef) -> Option<String> {
        self.shown().tapes().waits_for(track)
    }

    /// Where run `run` of the shown session starts and ends; `None` for a run it does not list, or one still written.
    /// The timeline glides to an imported file's run so (FILE-5).
    pub fn run_span(&self, run: RunId) -> Option<(SessionTime, SessionTime)> {
        let session = self.shown();
        let tapes = session.tapes();
        let (_, run) = tapes.run(run)?;
        Some((run.start(), run.end()?))
    }

    /// Whether the shown session holds a dated run, by its file or its device (FILE-13): its timeline folds long gaps.
    pub fn dated(&self) -> bool {
        let session = self.shown();
        let tapes = session.tapes();
        let wall_zero = tapes.captures().session().wall_zero();
        tapes
            .list()
            .iter()
            .flat_map(sw_session::Tape::runs)
            .any(|run| session::run_date(run, wall_zero).is_some())
    }

    /// Seconds of a gap without data from which the timeline of a dated session folds it: `session.fold_from`.
    pub fn fold_from(&self) -> ww_si::Secs<u32> {
        locked(&self.process.tape_settings).fold_from
    }

    /// The shown session's name: its project's, or the name it was made with, such as `untitled`.
    pub fn session_name(&self) -> String {
        self.shown().info().name.into_inner()
    }

    /// Whether a capture of any open session records, such as for the app to ask before a restart (PLAT-48).
    pub fn any_records(&self) -> bool {
        self.process.records()
    }

    /// The open sessions a quit asks about first, as they have unsaved changes, or waits for, as a save of them runs
    /// (PLAT-8); oldest first.
    pub fn unfinished(&self) -> Vec<Unfinished> {
        quitting::unfinished(&self.process)
    }

    /// Ends every open session as the process quits, once (PLAT-8): its recording and runs end, the jobs that write to
    /// its store are asked to stop, and its file closes with its final index, each run on its tape. An untitled project
    /// with something in it spills to the untitled folder first. Waits for a save or a spill that runs, and for another
    /// quit. What is remembered of the devices and not in its file yet is written too. What fails is logged.
    pub fn quit(&self) {
        quitting::quit(&self.process);
        self.process.keeper.write_rest();
    }

    /// Whether the shown session records: the timeline follows its time while it does. Takes no lock of the session.
    pub fn records(&self) -> bool {
        self.shown().recording().load(Ordering::Acquire)
    }

    /// The store the shown session's tapes are written to, for the timeline to read.
    pub fn captures(&self) -> Captures {
        self.shown().tapes().captures().clone()
    }

    /// The open chart tiles, which commands open and set (TL-375).
    pub fn chart_board(&self) -> &sw_chart_board::Board {
        &self.process.chart_board
    }

    /// The open charts of tables, which commands open and set (DATA-21); a clone is the same board.
    pub fn table_board(&self) -> Arc<sw_chart_board::Board<sw_chart_board::TableSpec>> {
        Arc::clone(&self.process.table_board)
    }

    /// How the items of each type the app knows are told as text: by the timeline as by `capture.items` (AI-20).
    pub fn describers(&self) -> &Arc<Describers> {
        &self.process.describers
    }

    /// The layout of the timeline the window shows, the bytes of an eventfull `Layout`; `None` for a project that keeps
    /// none yet. A comparison (PLAT-32) always has one.
    pub fn view_layout(&self) -> Option<Vec<u8>> {
        self.shown().tapes().view_layout()
    }

    /// How many times the tapes a window shows moved: to another store, as a project opened, was saved under a new
    /// name or closed, or to another session as the focus or a window's connection moved. A reader of
    /// [Self::captures] reads it again when this moves. Takes no lock.
    pub fn stores(&self) -> u64 {
        self.process.counts.shown.load(Ordering::Acquire)
    }

    /// Keeps the saved layouts, the saved I2C lists, what is remembered of each device, how each agent's tile was started
    /// and what the person always allows agents in `folders`, and confines an agent's layout files to its layouts folder.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn use_folders(&self, folders: sw_paths::Folders) {
        self.remember_in(folders.sources());
        self.process.agents.keep_in(folders.agents());
        let wall_zero = sw_api_types::WallTime::new(ww_si::Nanos::new(self.process.clock.wall_zero().0));
        self.process.actors.keep_in(&folders.allowed_agents(), wall_zero);
        self.process.agents.keep_projects_in(folders.projects());
        *locked(&self.process.files) = Some(Arc::new(layouts::Files::new(folders)));
    }

    /// Opens and saves projects through `files`, the page the process runs in, where it has no folders (PLAT-6).
    pub fn use_page_files(&self, files: Arc<dyn PageFiles>) {
        *locked(&self.process.page_files) = Some(files);
    }

    /// Lets a layout arrange the app shell through `arranger`: a save asks it for the arrangement, a load hands the
    /// layout's to it.
    pub fn use_arranger(&self, arranger: Arc<dyn Arranger>) {
        *locked(&self.process.arranger) = Some(arranger);
    }

    /// Lets the `scripts` commands check and run texts in `language`, for a person as `settings` say (SCR-1).
    pub fn use_scripts(&self, language: Arc<dyn sw_script::Language>, settings: sw_settings::ScriptsSettings) {
        self.process.scripts.use_language(language, settings);
    }

    /// What this system does not close to a script, shown where one is started; `None` when there is nothing to say.
    #[must_use]
    pub fn scripts_stay_open(&self) -> Option<String> {
        self.process.scripts.language().and_then(|language| language.stays_open())
    }

    /// Why this app writes, checks and runs no script; `None` when it does.
    #[must_use]
    pub fn no_scripts(&self) -> Option<&'static str> {
        self.process.scripts.language().is_none().then_some(sw_scripts::NO_LANGUAGE)
    }

    /// Lets the `updates` commands act on the app's releases through `updater` (PLAT-48).
    pub fn use_updater(&self, updater: Arc<dyn Updater>) {
        *locked(&self.process.updater) = Some(updater);
    }

    /// Sets the kinds of widget the app has, which `layouts.open_widget` opens.
    pub fn set_widget_kinds(&self, kinds: impl IntoIterator<Item = String>) {
        locked(&self.process.layout).set_kinds(kinds);
    }

    /// Sets what `actor` does in the session shown, as a face sees it from the actor's calls, and tells the callers
    /// that follow the presence there.
    ///
    /// # Errors
    ///
    /// [ViewError::Limit] when as many other actors are present as the view holds.
    pub fn set_activity(&self, actor: sw_api_types::ActorId, activity: ActivityOwned) -> Result<(), ViewError> {
        let session = self.shown();
        session.view().set_activity(actor, activity)?;
        session.publish_presence();
        Ok(())
    }

    /// Takes the presets of the bursts lanes from the app's `settings`: what `session.analyses.presets` lists, at most
    /// [sw_session_api::PRESETS_MAX]. Those it leaves out are named with why.
    pub fn use_bursts_presets(&self, settings: &sw_settings::BurstsSettings) -> Vec<PresetLeftOut> {
        let (taken, left_out) = sw_jobs::bursts::presets(settings);
        *locked(&self.process.analysis_presets) = taken;
        self.process.note(ChangeKind::Jobs);
        left_out
    }

    /// Finds the API snapshots that the bundle of a track's items leaves out with `resolver`: a rate's filter on a
    /// field of a quantity type needs them (TL-17). Without one, such a filter is refused.
    pub fn set_snapshots(&self, resolver: &'static ww_snapshots::Resolver) {
        *locked(&self.process.snapshots) = Some(resolver);
    }

    /// What finds the API snapshots that the bundle of a track's items leaves out: the one [Self::set_snapshots] gave,
    /// if any. The start page's demo reads its CAN frames' fields with it (PLAT-61).
    pub fn snapshots(&self) -> Option<&'static ww_snapshots::Resolver> {
        *locked(&self.process.snapshots)
    }

    /// Has exported files name `version` of the app as their writer, not the one built. A test that shows a file or its size
    /// gives a fixed one, so a release changes nothing in it.
    pub fn set_app_version(&self, version: &str) {
        version.clone_into(&mut locked(&self.process.app_version));
    }

    /// Takes the definitions of the types the app knows by itself (PLAT-77): the timeline shows a type by them where
    /// the project's file has only its name.
    pub fn set_known_types(&self, known: &'static ww_snapshots::Set) {
        *locked(&self.process.known_types) = Some(known);
    }

    /// The decoders of the items of every type the app knows, for a lane and for a question over the project.
    pub fn item_decoders(&self) -> sw_reader::Decoders {
        self.process.item_decoders()
    }

    /// The definitions [Self::set_known_types] gave, if any.
    pub fn known_types(&self) -> Option<&'static ww_snapshots::Set> {
        *locked(&self.process.known_types)
    }

    /// Acts that could not be written because the tapes were full, in every session.
    pub fn unrecorded(&self) -> u64 {
        self.process.counts.unrecorded.load(Ordering::Relaxed)
    }
}

/// The model of `ScopewrightApi`, decoded once: the gate reads app commands' arguments with it, a face its schema.
pub fn api() -> Arc<ApiBundleOwned> {
    static API: OnceLock<Arc<ApiBundleOwned>> = OnceLock::new();
    API.get_or_init(|| {
        let mut bundle =
            <ApiBundleOwned as ww_api::prelude::DeserializeShrinkWrapOwned>::from_ww_bytes_owned(&sw_api::SCOPEWRIGHT_API_BUNDLE)
                .expect("the bundle built into sw_api decodes");
        ww_self::generics::prepare(&mut bundle).expect("the generics of sw_api's own bundle instantiate");
        Arc::new(bundle)
    })
    .clone()
}
