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
mod app_reads;
mod areas;
mod asked;
mod asking;
mod blocks;
mod capture;
mod charts;
mod colour;
mod compare;
#[cfg(feature = "test-support")]
mod counting_updater;
#[path = "../../sw_data_commands/src/area.rs"]
mod data;
#[path = "../../sw_data_commands/src/asks.rs"]
mod data_asks;
#[path = "../../sw_data_commands/src/derive.rs"]
mod data_derive;
#[path = "../../sw_data_commands/src/entries.rs"]
mod data_entries;
#[path = "../../sw_data_commands/src/files.rs"]
mod data_files;
#[path = "../../sw_data_commands/src/import.rs"]
mod data_import;
#[path = "../../sw_data_commands/src/places/mod.rs"]
mod data_places;
#[path = "../../sw_data_commands/src/recipes.rs"]
mod data_recipes;
#[path = "../../sw_data_commands/src/settings.rs"]
mod data_settings;
#[path = "../../sw_data_commands/src/shown.rs"]
mod data_shown;
#[path = "../../sw_data_commands/src/steps.rs"]
mod data_steps;
#[path = "../../sw_data_commands/src/tables.rs"]
mod data_tables;
mod demo;
mod demo_data;
mod demo_dongle;
mod demo_fill;
mod demo_parts;
mod demo_reset;
#[cfg(not(target_arch = "wasm32"))]
mod disk;
mod edits;
mod export_host;
mod export_programs;
mod extent;
mod extract;
#[cfg(feature = "test-support")]
mod fake_photographer;
#[cfg(feature = "test-support")]
mod fake_report_desk;
#[cfg(feature = "test-support")]
mod fake_tiler;
#[cfg(feature = "test-support")]
mod fake_videographer;
mod far_reads;
#[cfg(not(target_arch = "wasm32"))]
mod file;
mod firmware_host;
mod following;
#[cfg(not(target_arch = "wasm32"))]
mod freeing;
mod gate;
mod held;
#[cfg(not(target_arch = "wasm32"))]
mod joining;
mod lane_checks;
mod layouts;
mod level_choice;
mod library_host;
mod link_host;
mod live;
mod made;
mod marks;
mod memory;
mod notify;
#[cfg(not(target_arch = "wasm32"))]
mod onto;
mod open_refused;
#[cfg(not(target_arch = "wasm32"))]
mod opened_elsewhere;
mod opening;
mod page_files;
mod panel_lanes;
mod pictures_host;
mod places;
mod process;
mod program_starts;
mod programs;
mod project;
mod quitting;
mod reaching;
mod read_only;
mod reading;
#[cfg(not(target_arch = "wasm32"))]
mod recent;
mod record_host;
mod recovery;
mod renaming;
mod reports;
mod root;
#[cfg(not(target_arch = "wasm32"))]
mod saving;
mod script_demo;
#[cfg(not(target_arch = "wasm32"))]
mod script_guards;
mod script_host;
mod seats;
mod sending;
mod session;
mod settings;
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
mod settled_tasks;
mod similar;
mod sound;
mod source_names;
mod span;
#[cfg(not(target_arch = "wasm32"))]
mod spilling;
mod standing;
mod start_stage;
mod state;
mod storing;
mod suggest;
mod tabs;
mod threads_area;
mod tiling;
mod tour;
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
pub use demo_data::{ExampleData, put_example_data};
#[cfg(feature = "test-support")]
pub use fake_photographer::FakePhotographer;
#[cfg(feature = "test-support")]
pub use fake_report_desk::FakeReportDesk;
#[cfg(feature = "test-support")]
pub use fake_videographer::FakeVideographer;
pub use gate::{BINDINGS_MAX, Gate};
pub use layouts::{ARRANGEMENT_WAIT_MAX, Arranger, IMPORT_TASK, LayoutsArea};
pub use memory::Limits;
pub use notify::NoticeOf;
pub use page_files::{PageFile, PageFiles};
pub use panel_lanes::{PanelLaneLink, PanelLaneTold};
pub use places::{Anchor, Placement, REVEALS_MAX, Reveal};
pub use programs::{Joined, Newcomer, ProgramError, Programs};
pub use project::{EXTENSION, ProjectError};
pub use quitting::Unfinished;
#[cfg(not(target_arch = "wasm32"))]
pub use reading::TASK as READ_TASK;
#[cfg(not(target_arch = "wasm32"))]
pub use recent::{open as open_file, show as show_folder};
pub use reports::{ReportAnswer, ReportAsked, ReportDesk, ReportFilled, ReportsArea};
#[cfg(not(target_arch = "wasm32"))]
pub use saving::TASK as SAVE_TASK;
pub use seats::SeatError;
pub use session::{FILE_OPEN_TASK, KEEP_TASK, OPEN_TASK, RECENT_TASK, SessionArea, UNTITLED};
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub use settled_tasks::SettledTasks;
#[cfg(not(target_arch = "wasm32"))]
pub use spilling::TASK as SPILL_TASK;
pub use start_stage::{COMMANDS_MAX, PASS, STAGE_TILES_MAX, STAGE_TRACKS_MAX, StageDesk, StageShown, StageState, StageStop, StartStage};
pub use state::PRESENCE_WATCHERS_MAX;
pub use sw_areas::{AREA_BYTES_MAX, AreaHold, AreaKept, AreaNoRoom, AreaPictures, AreaPixels, AreaShown, ForAgents, ReportPngs};
pub use sw_capture::Tick;
pub use sw_entries::EditTold;
pub use sw_jobs::Ended;
pub use sw_jobs::bursts::PresetLeftOut;
pub use sw_library::LibraryArea;
pub use sw_links::{Followed, HandOver, HandOverError, LinkCard};
pub use sw_looks::{Listening, Wake};
pub use sw_pictures::{
    Develop, FilmOf, FilmWanted, Framed, PICTURE_TASK, PICTURE_WAIT_MAX, Photographer, PictureArea, RenderWanted, VOICE_ANSWER_MAX,
    VOICES_WANTED_MAX, VideoArea, Videographer, VoiceAnswer, VoiceWanted, VoiceWantedId, Wanted,
};
pub use sw_recording::firmware::FirmwareArea;
pub use sw_recording::hub::HubArea;
pub use sw_recording::keeper::Keeper;
pub use sw_recording::waiting::WaitingLane;
pub use sw_script_track::{StartKeeper, Tried};
pub use sw_scripts::{ScriptDraft, ScriptsEnd, StaysOn};
pub use sw_session::{Asked, MarkSpot, MarkerShown, PlayAsk, RunsExtent, SoundsChosen, markers};
pub use sw_session_host::feed::CHANGE_READERS_MAX;
pub use sw_session_host::mounts::{DEVICES_MAX, KEY_WATCHERS_MAX, MountError};
pub use sw_session_host::unbuilt::{Unbuilt, unbuilt};
#[cfg(feature = "test-support")]
pub use sw_tiling::FakeTiler;
pub use sw_tiling::{
    Desk, DeskKey, HANDS_WAIT_MAX, HandsOn, Order, RUN_PAUSE_MAX, RUNS_MAX, TILES_WAIT_MAX, Teller, Terminal, TileHere, TileSeen, Tiler,
    TilesTold, Viewer,
};
pub use undo_next::{NextStep, NextSteps};
pub use updates::{Updater, UpdatesArea, UpdatesReply};
pub use view::ViewArea;
pub use window::{ConnectionError, Holding, WINDOWS_MAX, Window, WindowError};
pub use working::{CallProject, WorkingProject};
pub use xy::{XyViewLink, XyWanted};

use process::Process;
use state::{Common, Session};
use std::sync::{Arc, OnceLock};
use sw_actors::Actors;
use sw_api_types::SessionId;
use sw_capture::{Captures, SessionClock};
use sw_devices::HubPort;
use sw_session::Tapes;
use sw_session_api::ChangeKind;
use sw_session_host::lock::locked;
use sw_session_host::{Clock, Tasks};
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
        let (tapes, project) = project::untitled(&folders, (record, clock.wall_zero()), &limits)?;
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
        let backend = acting::device(backend, &self.process, role, None);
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
