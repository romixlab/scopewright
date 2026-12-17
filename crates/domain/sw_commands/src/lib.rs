//! Implements the command API: checks each call against the caller's policy, dispatches to the domain crates, logs
//! edits per actor.
//!
//! [Commands] implements `sw_api`'s root, [sw_api::Scopewright], and [Gate] decides every call made through it: wrapped as
//! [Served], a call reaches [Commands] only once the gate asked [sw_actors::Actors] and the answer allows
//! it, at once or after a person approved. A device is mounted under its role ([Commands::mount]) and reached as
//! `devices.<role>`; each call on it that acts on hardware lands on the Who track as an act, with the actor, what
//! let it run and how it ended.

mod acting;
mod actors;
mod calls;
mod capture;
#[cfg(not(target_arch = "wasm32"))]
mod clock;
mod devices;
mod edits;
mod feed;
mod gate;
mod held;
mod host;
mod hub;
mod jobs;
mod latest;
mod layouts;
mod library;
mod lines;
mod lock;
mod marks;
mod project;
mod read;
mod record;
mod root;
mod session;
mod shared;
#[cfg(not(target_arch = "wasm32"))]
mod sound;
mod sources;
#[cfg(not(target_arch = "wasm32"))]
mod spectrogram;
#[cfg(not(target_arch = "wasm32"))]
mod spectrograms;
#[cfg(not(target_arch = "wasm32"))]
mod tasks;
mod view;

pub use actors::ActorsArea;
pub use capture::CaptureArea;
#[cfg(not(target_arch = "wasm32"))]
pub use clock::SystemClock;
pub use devices::{DEVICES_MAX, KEY_WATCHERS_MAX, MountError};
pub use feed::CHANGE_READERS_MAX;
pub use gate::{BINDINGS_MAX, Gate};
pub use host::{Clock, Tasks};
pub use hub::HubArea;
pub use layouts::{ARRANGEMENT_WAIT_MAX, Arranger, LayoutsArea};
pub use library::LibraryArea;
pub use project::{EXTENSION, ProjectError};
pub use session::{SessionArea, UNTITLED};
pub use shared::SESSION;
#[cfg(not(target_arch = "wasm32"))]
pub use tasks::Threads;
pub use view::{PRESENCE_WATCHERS_MAX, ViewArea};

use lock::locked;
use shared::Shared;
use std::sync::atomic::Ordering;
use std::sync::{Arc, OnceLock};
use sw_actors::Actors;
use sw_api_types::eventfull_core::AnchorOwned;
use sw_api_types::{ActorId, SessionTime, TargetOwned, TrackId};
use sw_capture::Captures;
use sw_devices::HubPort;
use sw_session::Tapes;
use sw_session_api::ChangeKind;
use sw_view_api::{ActivityOwned, ViewError};
use wire_weaver::authorize::Authorized;
use wire_weaver::slot::MountBackend;
use ww_self::ApiBundleOwned;

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_decode as _;

/// The command API as callers reach it: [Commands] behind its [Gate].
pub type Served = Authorized<Commands, Arc<Gate>>;

/// The implementation of the command API: the actors, the devices mounted under their roles, the tapes.
#[derive(Clone)]
pub struct Commands {
    shared: Arc<Shared>,
}

impl Commands {
    /// The command API over `actors`, on `clock`, its background work run by `tasks`, its tapes in a store in memory,
    /// numbered from `record`.
    pub fn new(actors: Arc<Actors>, clock: Arc<dyn Clock>, tasks: Arc<dyn Tasks>, record: [u8; 16]) -> Self {
        let captures = Captures::in_memory().expect("a store in memory of a fixed bound opens");
        Self::with_captures(actors, clock, tasks, captures, record)
    }

    /// [Self::new] with the tapes in `captures`.
    pub fn with_captures(actors: Arc<Actors>, clock: Arc<dyn Clock>, tasks: Arc<dyn Tasks>, captures: Captures, record: [u8; 16]) -> Self {
        let shared = Shared::new(actors, clock, tasks, Tapes::new(captures, record), record);
        Self { shared: Arc::new(shared).following_actors() }
    }

    /// [Self::new] on files: an untitled project in a scratch folder of its own under `folders`' untitled folder,
    /// opened and saved as project files, with the saved layouts in `folders` as [Self::use_folders] keeps them.
    ///
    /// # Errors
    ///
    /// [ProjectError] when the scratch folder or its project cannot be made.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn on_files(
        actors: Arc<Actors>,
        clock: Arc<dyn Clock>,
        tasks: Arc<dyn Tasks>,
        folders: sw_paths::Folders,
        record: [u8; 16],
    ) -> Result<Self, ProjectError> {
        let mut project = project::Project::new(folders.clone(), record);
        let (captures, scratch) = project.untitled()?;
        project.settle(None, Some(scratch));
        let commands = Self::with_captures(actors, clock, tasks, captures, record);
        *locked(&commands.shared.project) = Some(project);
        commands.use_folders(folders);
        Ok(commands)
    }

    /// The command API behind its gate: every call asks the actors first.
    pub fn served(self) -> Served {
        let gate = Arc::new(Gate::new(self.shared.clone()));
        Authorized::new(self, gate).with_api(api())
    }

    /// Mounts `backend` under `role`, in place of what was there: `devices.<role>` reaches it. A role keeps its
    /// index for the life of the process.
    ///
    /// # Errors
    ///
    /// [MountError] for a role that isn't one, and past [DEVICES_MAX] roles.
    pub fn mount(&self, role: &str, backend: Arc<dyn MountBackend>) -> Result<u32, MountError> {
        let backend = acting::around(backend, &self.shared, role);
        let mounted = self.shared.devices.mount(role, backend);
        sources::follow(&self.shared);
        self.shared.note(ChangeKind::Devices);
        mounted
    }

    /// Reaches the WireWeaver hub through `port`: `hub` commands list its devices and connect them under roles. Each
    /// device gets its role as it arrives.
    pub fn use_hub(&self, port: Arc<dyn HubPort>) {
        let session = Arc::downgrade(&self.shared);
        port.follow(Arc::new(move |found| {
            let Some(shared) = session.upgrade() else { return };
            let Some(found) = found else { return hub::lost(&shared) };
            if let Err(error) = hub::arrange(&shared, found) {
                marks::not_mounted(&error);
            }
        }));
        *locked(&self.shared.hub) = Some(port);
    }

    /// Takes the device under `role` out; its index stays the role's.
    pub fn unmount(&self, role: &str) {
        if self.shared.devices.unmount(role) {
            self.shared.note(ChangeKind::Devices);
        }
    }

    /// The actors the gate asks.
    pub fn actors(&self) -> &Arc<Actors> {
        &self.shared.actors
    }

    /// The clock the session runs on.
    pub fn clock(&self) -> &Arc<dyn Clock> {
        &self.shared.clock
    }

    /// The session's time now, on its clock.
    pub fn now(&self) -> SessionTime {
        self.shared.clock.now()
    }

    /// The track of `actor`'s lane on the Who track of the newest tape it acted on.
    pub fn who_lane(&self, actor: ActorId) -> Option<TrackId> {
        let tapes = self.shared.tapes();
        tapes.list().iter().rev().find_map(|tape| tape.who()?.lane(actor))
    }

    /// The targets of the command API that the project's `anchors` are, in order; `None` for one it has none for.
    /// The timeline's commentary lane names what it comments on so.
    pub fn targets_of(&self, anchors: &[AnchorOwned]) -> Vec<Option<TargetOwned>> {
        self.shared.tapes().targets_of(anchors)
    }

    /// The store the tapes are written to, for the timeline to read.
    pub fn captures(&self) -> Captures {
        self.shared.tapes().captures().clone()
    }

    /// How many times the tapes moved to another store, as a project opened, saved under a new name or closed: a
    /// reader of [Self::captures] reads it again when this moves. Takes no lock.
    pub fn stores(&self) -> u64 {
        self.shared.stores.load(Ordering::Acquire)
    }

    /// Keeps the saved layouts and the saved I2C lists in `folders`, and confines an agent's layout files to its
    /// layouts folder.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn use_folders(&self, folders: sw_paths::Folders) {
        *locked(&self.shared.files) = Some(Arc::new(layouts::Files::new(folders)));
    }

    /// Lets a layout arrange the app shell through `arranger`: a save asks it for the arrangement, a load hands the
    /// layout's to it.
    pub fn use_arranger(&self, arranger: Arc<dyn Arranger>) {
        *locked(&self.shared.arranger) = Some(arranger);
    }

    /// Sets the kinds of widget the app has, which `layouts.open_widget` opens.
    pub fn set_widget_kinds(&self, kinds: impl IntoIterator<Item = String>) {
        locked(&self.shared.layout).set_kinds(kinds);
    }

    /// Sets what `actor` does, as a face sees it from the actor's calls, and tells the callers that follow the
    /// presence.
    ///
    /// # Errors
    ///
    /// [ViewError::Limit] when as many other actors are present as the view holds.
    pub fn set_activity(&self, actor: sw_api_types::ActorId, activity: ActivityOwned) -> Result<(), ViewError> {
        self.shared.view().set_activity(actor, activity)?;
        self.shared.publish_presence();
        Ok(())
    }

    /// Acts that could not be written because the tapes were full.
    pub fn unrecorded(&self) -> u64 {
        self.shared.unrecorded.load(Ordering::Relaxed)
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
