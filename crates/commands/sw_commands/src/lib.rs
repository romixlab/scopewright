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

// the futures of the command levels nest deeper than the default of 128
#![recursion_limit = "256"]

mod acting;
mod actors;
mod app_reads;
mod areas;
mod arranged;
mod asked;
mod asking;
mod attaching;
mod bands;
mod blocks;
mod bus_calls;
mod camera;
mod camera_inputs;
mod camera_leave;
mod camera_record;
mod can_calls;
mod capture;
mod charts;
mod closing;
mod colour;
mod comings;
mod commands;
mod compare;
#[cfg(feature = "test-support")]
mod counting_updater;
mod cutting;
mod data_host;
mod decoders;
mod default_colour;
mod demo;
mod demo_arm;
mod demo_data;
mod demo_dongle;
mod demo_fill;
mod demo_parts;
mod demo_reset;
mod demo_steps;
#[cfg(not(target_arch = "wasm32"))]
mod disk;
#[cfg(not(target_arch = "wasm32"))]
mod disk_left;
mod edits;
mod edits_for;
mod export_host;
mod export_programs;
mod extent;
mod extract;
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
mod fake_disk;
#[cfg(feature = "test-support")]
mod fake_photographer;
#[cfg(feature = "test-support")]
mod fake_report_desk;
#[cfg(feature = "test-support")]
mod fake_tiler;
#[cfg(feature = "test-support")]
mod fake_videographer;
mod far_reads;
mod finishing;
mod firmware_host;
mod following;
#[cfg(not(target_arch = "wasm32"))]
mod freeing;
mod gate;
#[cfg(not(target_arch = "wasm32"))]
mod joining;
mod keep_told;
mod known_analyses;
mod lane_checks;
mod lasting;
mod layout_host;
mod level_choice;
mod library_host;
mod limits;
mod link_host;
mod live;
mod logic_host;
mod logic_takes;
mod made;
mod making;
mod marks;
mod memory;
#[cfg(not(target_arch = "wasm32"))]
mod moves;
mod net;
mod newer_refused;
mod notify;
mod onlookers;
mod open_refused;
#[cfg(not(target_arch = "wasm32"))]
mod opened_elsewhere;
mod opening;
mod page_files;
mod panel_files;
mod panels_host;
mod pictures_host;
mod ports;
mod poses;
mod process;
mod program_starts;
mod programs;
mod project;
mod quitting;
mod reaching;
mod read_only;
#[cfg(not(target_arch = "wasm32"))]
mod recent;
mod record_host;
mod recording;
mod recovery;
#[cfg(not(target_arch = "wasm32"))]
mod references;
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
mod served;
mod session;
mod settings;
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
mod settled_tasks;
mod share;
mod show_target;
mod similar;
mod slot_acts;
mod sound_host;
mod source_names;
mod span;
#[cfg(not(target_arch = "wasm32"))]
mod spilling;
mod start_stage;
mod starting;
mod state;
#[cfg(not(target_arch = "wasm32"))]
mod store_jobs;
mod storing;
mod suggest;
mod tabs;
mod threads_area;
mod traffic;
mod turns;
mod undo_next;
mod updates;
mod view;
mod window;
mod working;

pub use actors::ActorsArea;
pub use areas::AreasArea;
pub use asking::{ASKING_MAX, Asking, AskingError};
pub use capture::CaptureArea;
pub use charts::ChartsHost;
pub use commands::{Commands, api};
#[cfg(feature = "test-support")]
pub use counting_updater::CountingUpdater;
pub use demo_data::{ExampleData, put_example_data};
pub use demo_steps::DEMO_TASK;
#[cfg(feature = "test-support")]
pub use fake_photographer::FakePhotographer;
#[cfg(feature = "test-support")]
pub use fake_report_desk::FakeReportDesk;
#[cfg(feature = "test-support")]
pub use fake_videographer::FakeVideographer;
pub use gate::{BINDINGS_MAX, Gate};
pub use lasting::{LinkFor, PROJECT_LOOK_TASK};
pub use limits::Limits;
pub use logic_takes::{LogicRow, LogicShot, logic_shot};
pub use ports::onlookers::{LOOK_LANES_MAX, LinkEnd, Look, Onlooker, OnlookerId, Picked, Pointed};
pub use ports::page_files::{PageFile, PageFiles};
pub use ports::reports::{ReportAnswer, ReportAsked, ReportDesk, ReportFilled};
pub use ports::share::Sharer;
pub use ports::share::{NewShare, ShareReply, Shown};
pub use ports::updates::{Updater, UpdatesReply};
pub use poses::Posed;
pub use process::notices::NoticeOf;
pub use process::works::WorkingProject;
pub use programs::{Joined, Newcomer, ProgramError, Programs};
pub use project::{EXTENSION, ProjectError};
pub use quitting::Unfinished;
#[cfg(not(target_arch = "wasm32"))]
pub use recent::{open as open_file, show as show_folder};
pub use reports::ReportsArea;
#[cfg(not(target_arch = "wasm32"))]
pub use saving::TASK as SAVE_TASK;
pub use seats::SeatError;
pub use served::Served;
pub use session::{FILE_OPEN_TASK, KEEP_TASK, OPEN_TASK, RECENT_TASK, SessionArea, TrackFields};
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub use settled_tasks::SettledTasks;
pub use share::ShareArea;
#[cfg(not(target_arch = "wasm32"))]
pub use spilling::TASK as SPILL_TASK;
pub use start_stage::{COMMANDS_MAX, PASS, STAGE_TILES_MAX, STAGE_TRACKS_MAX, StageDesk, StageShown, StageState, StageStop, StartStage};
pub use starting::SESSION;
pub use state::PRESENCE_WATCHERS_MAX;
pub use state::UNTITLED;
pub use sw_areas::{AREA_BYTES_MAX, AreaHold, AreaKept, AreaNoRoom, AreaPictures, AreaPixels, AreaShown, ForAgents, NoCameras, ReportPngs};
pub use sw_camera_in::CameraPicture;
pub use sw_capture::{Tick, TickSpan, TrackId};
pub use sw_entries::EditTold;
pub use sw_jobs::Ended;
pub use sw_jobs::bursts::PresetLeftOut;
pub use sw_layout_commands::layouts::{ARRANGEMENT_WAIT_MAX, Arranger, IMPORT_TASK};
pub use sw_layout_commands::panel_lanes::{PanelLaneLink, PanelLaneTold};
pub use sw_layout_commands::places::{Anchor, Placement, REVEALS_MAX, Reveal};
pub use sw_layout_commands::xy::{XyViewLink, XyWanted};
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
pub use sw_session::{
    Asked, FieldsShown, Led, MarkSpot, MarkerShown, PlayAsk, PlayheadPut, RowAt, RunsExtent, SoundsChosen, fields_shown, markers, row_names,
};
pub use sw_session_host::feed::{CHANGE_READERS_MAX, PERSON_READERS_MAX};
pub use sw_session_host::mounts::{DEVICES_MAX, KEY_WATCHERS_MAX, MountError};
pub use sw_session_host::unbuilt::{Unbuilt, unbuilt};
#[cfg(not(target_arch = "wasm32"))]
pub use sw_sound_commands::READ_TASK;
#[cfg(feature = "test-support")]
pub use sw_tiling::FakeTiler;
pub use sw_tiling::{
    CameraLeave, Desk, DeskKey, HANDS_WAIT_MAX, HandsOn, Order, RUN_PAUSE_MAX, RUNS_MAX, TILES_WAIT_MAX, Teller, Terminal, TileHere,
    TileSeen, Tiler, TilesTold, Viewer,
};
pub use undo_next::{NextStep, NextSteps};
pub use updates::UpdatesArea;
pub use view::ViewArea;
pub use window::{ConnectionError, Holding, WINDOWS_MAX, Window, WindowError};
pub use working::CallProject;
