//! The command API root: every action a person, an agent or a script can take, one wire_weaver trait per area,
//! each with its effect.
//!
//! [ScopewrightApi] joins the areas and mounts each connected device's own API under its role:
//! `devices.pw0.plug.vbus_cycle`. A panel, the palette, a shortcut and an agent over MCP all call the same
//! commands; `sw_commands` implements the root behind one gate.
//!
//! [SCOPEWRIGHT_API_BUNDLE] is the API's model as bytes, with docs: what `ww_json` needs to turn commands into JSON
//! and back, and to write their JSON Schema (`schema/unreleased.json`, numbered `schema/v{VERSION}.json` at a
//! release).
#![cfg_attr(not(feature = "std"), no_std)]

pub use sw_actors_api;
pub use sw_analyses_api;
pub use sw_api_types;
pub use sw_areas_api;
pub use sw_camera_api;
pub use sw_capture_api;
pub use sw_charts_api;
pub use sw_data_api;
pub use sw_devices_api;
pub use sw_exports_api;
pub use sw_firmware_api;
pub use sw_items;
pub use sw_layouts_api;
pub use sw_library_api;
pub use sw_net_api;
pub use sw_panels_api;
pub use sw_picture_api;
pub use sw_poses_api;
pub use sw_report_api;
pub use sw_script_api;
pub use sw_session_api;
pub use sw_share_api;
pub use sw_traffic_api;
pub use sw_updates_api;
pub use sw_view_api;
use ww_api::prelude::*;
// `mounts!` names the key type `ww_api::mount::MountName`, whose companion level comes from ww_keyed.
use ww_keyed as _;

/// The version of the command API's contract, the number of its snapshot `schema/v{VERSION}.json`.
pub const VERSION: u32 = 47;

ww_codegen!(crate::ScopewrightApi, bundle = "with_docs");

/// Every command of Scopewright, by area, and the devices mounted by role.
#[ww_api_root]
pub trait ScopewrightApi {
    /// Sessions, projects, tapes, sources, decoders, comments, undo, jobs and the change feed.
    ww_impl!(session: sw_session_api::SessionApi);
    /// Recording and bounded reads of tracks.
    ww_impl!(capture: sw_capture_api::CaptureApi);
    /// The devices the hub finds and the roles bound to them.
    ww_impl!(hub: sw_devices_api::HubApi);
    /// The shared view: selection, cursors, visible range, markers, pointers and presence.
    ww_impl!(view: sw_view_api::ViewApi);
    /// Layouts and the widgets of the current one.
    ww_impl!(layouts: sw_layouts_api::LayoutsApi);
    /// The decoders and register maps the app knows.
    ww_impl!(library: sw_library_api::LibraryApi);
    /// Actors, policies, grants, approvals and acts.
    ww_impl!(actors: sw_actors_api::ActorsApi);
    /// The running and kept releases of the app: check, download, switch and restart (PLAT-48).
    ww_impl!(updates: sw_updates_api::UpdatesApi);
    /// Scripts: their texts, their check and their runs (SCR-1).
    ww_impl!(scripts: sw_script_api::ScriptsApi);
    /// Pictures of what the app shows, each told in text (AI-33).
    ww_impl!(picture: sw_picture_api::PictureApi);
    /// What the person drew around in a window, and the agents that got it (PLAT-79).
    ww_impl!(areas: sw_areas_api::AreasApi);
    /// Bug reports about the app: filled in by anyone, sent by the person alone (PLAT-80).
    ww_impl!(reports: sw_report_api::ReportsApi);
    /// What a project keeps beside its recordings: tables, grids, files, scripts and settings by path (DATA-1).
    ww_impl!(data: sw_data_api::DataApi);
    /// Charts of numbers from their descriptions, read or drawn to a file (AI-43).
    ww_impl!(charts: sw_charts_api::ChartsApi);
    /// The packets of network captures (NET-1).
    ww_impl!(net: sw_net_api::NetApi);
    /// The firmware of the devices: the latest release, and the update of one or several (DEV-4).
    ww_impl!(firmware: sw_firmware_api::FirmwareApi);
    /// The frames of recorded cameras, and the view that shows them (CAM-1).
    ww_impl!(camera: sw_camera_api::CameraApi);
    /// Pose sets: which track moves which joint of a robot, and its pose at a time (FILE-31).
    ww_impl!(poses: sw_poses_api::PosesApi);

    /// The packets of this PC's network cards and USB buses, recorded as they come (NET-8).
    ww_impl!(traffic: sw_traffic_api::TrafficApi);

    /// Projects shared by link and those of other PCs opened by one: every command is the person's alone (SHR-1).
    ww_impl!(share: sw_share_api::ShareApi);
    /// The panel files of a project: their check, what their parts show, and a value set by one (DEV-41).
    ww_impl!(panels: sw_panels_api::PanelsApi);
    /// Each connected device's own API, keyed by its role: `devices.pw0`.
    mounts!(devices);
}

/// `Scopewright`, the root as an async trait that `sw_commands` implements; `ScopewrightByPath`, the same reached
/// by path with the bytes of arguments: what a face that has JSON calls; `ScopewrightPromises`, its calls as
/// promises run on a runtime, off the GUI thread (PLAT-53).
#[cfg(feature = "local")]
mod local {
    wire_weaver::ww_codegen!(crate::ScopewrightApi, local_trait = "Scopewright", promise_client = "ScopewrightPromises");
}
#[cfg(feature = "local")]
pub use local::*;

#[cfg(feature = "local")]
mod caller;
#[cfg(feature = "local")]
pub use caller::Caller;
#[cfg(feature = "local")]
mod changed;
#[cfg(feature = "local")]
pub use changed::DeviceChanged;
