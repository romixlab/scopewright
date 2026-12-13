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
mod capture;
#[cfg(not(target_arch = "wasm32"))]
mod clock;
mod devices;
mod edits;
mod feed;
mod gate;
mod held;
mod hub;
mod latest;
mod layouts;
mod marks;
mod project;
mod read;
mod record;
mod root;
mod session;
mod sources;
#[cfg(not(target_arch = "wasm32"))]
mod tasks;
mod unserved;
mod view;

pub use actors::ActorsArea;
pub use capture::CaptureArea;
#[cfg(not(target_arch = "wasm32"))]
pub use clock::SystemClock;
pub use devices::{DEVICES_MAX, KEY_WATCHERS_MAX, MountError};
pub use feed::CHANGE_READERS_MAX;
pub use gate::{BINDINGS_MAX, Gate};
pub use hub::HubArea;
pub use layouts::{ARRANGEMENT_WAIT_MAX, Arranger, LayoutsArea};
pub use project::{EXTENSION, ProjectError};
pub use session::{SESSION, SessionArea, UNTITLED};
#[cfg(not(target_arch = "wasm32"))]
pub use tasks::Threads;
pub use unserved::Unserved;
pub use view::{PRESENCE_WATCHERS_MAX, ViewArea};

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use sw_actors::{Actors, Moved};
use sw_api_types::{ActViewOwned, ActorId, ActorKind, SessionTime, TrackId, TrackRef};
use sw_capture::Captures;
use sw_devices::HubPort;
use sw_layouts::Current;
use sw_session::{Doer, Tapes, View};
use sw_session_api::ChangeKind;
use sw_view_api::{ActivityOwned, PresenceOwned, ViewError};
use wire_weaver::CallContext;
use wire_weaver::authorize::Authorized;
use wire_weaver::call::{BoxFuture, CallError, CommonCall};
use wire_weaver::slot::MountBackend;
use ww_api::prelude::MaxLen;
use ww_api::ww_error::{CommonErrorOwned, DetailOwned};
use ww_self::ApiBundleOwned;

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_decode as _;

/// The session's clock, given to [Commands] so tests run on a clock of their own.
pub trait Clock: Send + Sync {
    /// The session time now.
    fn now(&self) -> SessionTime;

    /// A future that is ready once the session time reaches `at`.
    fn sleep_until(&self, at: SessionTime) -> BoxFuture<'static, ()>;
}

/// Runs the session's background work, given to [Commands] so tests run it on a runtime of their own.
pub trait Tasks: Send + Sync {
    /// Runs `work`, called `name`, until it is done, off the caller's thread.
    ///
    /// # Errors
    ///
    /// When the work cannot be started, such as on a host out of threads.
    fn spawn(&self, name: &str, work: BoxFuture<'static, ()>) -> std::io::Result<()>;
}

/// The command API as callers reach it: [Commands] behind its [Gate].
pub type Served = Authorized<Commands, Arc<Gate>>;

/// The implementation of the command API: the actors, the devices mounted under their roles, the tapes.
#[derive(Clone)]
pub struct Commands {
    shared: Arc<Shared>,
}

/// What [Commands], the [Gate] and the mounted devices share.
struct Shared {
    actors: Arc<Actors>,
    clock: Arc<dyn Clock>,
    tasks: Arc<dyn Tasks>,
    tapes: Mutex<Tapes>,
    /// The record of the process, which numbers the runs of the tapes.
    record: [u8; 16],
    /// Where the project lies on disk; none for a session in memory.
    project: Mutex<Option<project::Project>>,
    /// How many times the tapes moved to another store: an open, a save under a new name, a close.
    stores: AtomicU64,
    view: Mutex<View>,
    layout: Mutex<Current>,
    files: Mutex<Option<Arc<layouts::Files>>>,
    /// The app shell a layout arranges, once the app gave one.
    arranger: Mutex<Option<Arc<dyn Arranger>>>,
    /// The callers that follow the presence of actors in the view.
    presence: Mutex<latest::Watchers<PresenceOwned, PRESENCE_WATCHERS_MAX>>,
    devices: devices::Devices,
    /// The WireWeaver hub, once the app gave one.
    hub: Mutex<Option<Arc<dyn HubPort>>>,
    /// The session's roles, the project's labels of devices, and the devices last found.
    roles: Mutex<hub::Bench>,
    bindings: Mutex<gate::Bindings>,
    /// What changed, for `session.changes`.
    feed: feed::Feed,
    /// Acts that could not be written because the tapes were full.
    unrecorded: AtomicU64,
}

impl Drop for Shared {
    /// Removes the scratch folder of an untitled project without tapes, comments and markers; one with some stays to
    /// be recovered.
    fn drop(&mut self) {
        // A lock poisoned by a panic leaves the folder.
        let (Ok(project), Ok(tapes)) = (self.project.get_mut(), self.tapes.get_mut()) else {
            return;
        };
        if let Some(project) = project
            && project.untitled_now()
            && tapes.list().is_empty()
            && !tapes.has_items()
        {
            project.drop_scratch();
        }
    }
}

impl Shared {
    fn tapes(&self) -> MutexGuard<'_, Tapes> {
        locked(&self.tapes)
    }

    fn view(&self) -> MutexGuard<'_, View> {
        locked(&self.view)
    }

    /// Runs `change` on the tapes, and notes what it changed of them.
    fn change_tapes<T>(&self, change: impl FnOnce(&mut Tapes) -> T) -> T {
        let (done, moved) = {
            let mut tapes = self.tapes();
            (change(&mut tapes), tapes.take_moved())
        };
        if moved.tapes {
            self.note(ChangeKind::Tapes);
        }
        if moved.recording {
            self.note(ChangeKind::Capture);
        }
        done
    }

    /// Runs `change` on the view, and notes it when the view is another one then.
    fn change_view<T>(&self, change: impl FnOnce(&mut View) -> T) -> T {
        let (done, moved) = {
            let mut view = self.view();
            let before = view.get().clone();
            (change(&mut view), *view.get() != before)
        };
        if moved {
            self.note(ChangeKind::View);
        }
        done
    }

    /// Notes that `what` changed, for the callers that follow the session's changes.
    fn note(&self, what: ChangeKind) {
        self.feed.note(what);
    }

    /// Gives the presence in the view to every caller that follows it.
    fn publish_presence(&self) {
        let now = self.view().presence();
        locked(&self.presence).publish(&now);
    }

    /// Writes `act` on the Who track of the current tape, opening a bench tape outside a recording.
    fn record(&self, act: ActViewOwned) {
        // An actor gone before its act is written is named by its id.
        let info = self.actors.get(act.actor);
        let fallback = format!("actor {:016x}", act.actor.0);
        let doer = match &info {
            Some(info) => Doer { name: info.name.as_str(), kind: info.kind },
            None => Doer { name: &fallback, kind: ActorKind::Tool },
        };
        // A full set of tapes keeps the act off the track; the session shows the tape limit, not each act.
        match self.change_tapes(|tapes| tapes.record_act(&act, doer)) {
            Ok(lane) => {
                let track = TrackRef { tape: lane.tape, track: lane.track };
                self.note(ChangeKind::Items { track, range: act.span, added: ww_si::Count::new(1) });
            }
            Err(error) => {
                self.unrecorded.fetch_add(1, Ordering::Relaxed);
                marks::unrecorded(&error);
            }
        }
    }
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
        let mut view = View::default();
        if let Ok(person) = actors.me(sw_actors::Connection(wire_weaver::ConnectionId::LOCAL.0)) {
            view.set_person(person.id);
        }
        let shared = Shared {
            actors,
            feed: feed::Feed::new(clock.clone(), record),
            clock,
            tasks,
            tapes: Mutex::new(Tapes::new(captures, record)),
            record,
            project: Mutex::default(),
            stores: AtomicU64::new(0),
            view: Mutex::new(view),
            layout: Mutex::default(),
            files: Mutex::default(),
            arranger: Mutex::default(),
            presence: Mutex::default(),
            devices: devices::Devices::default(),
            hub: Mutex::default(),
            roles: Mutex::default(),
            bindings: Mutex::new(gate::Bindings::default()),
            unrecorded: AtomicU64::new(0),
        };
        let shared = Arc::new(shared);
        let session = Arc::downgrade(&shared);
        shared.actors.follow(Arc::new(move |moved| {
            let Some(shared) = session.upgrade() else { return };
            shared.note(match moved {
                Moved::Actors => ChangeKind::Actors,
                Moved::Grants => ChangeKind::Grants,
                Moved::Approval(approval) => ChangeKind::Approval(approval),
            });
        }));
        Self { shared }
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
        mount(&self.shared, role, backend)
    }

    /// Reaches the WireWeaver hub through `port`: `hub` commands list its devices and connect them under roles. Each
    /// device gets its role as it arrives.
    pub fn use_hub(&self, port: Arc<dyn HubPort>) {
        let session = Arc::downgrade(&self.shared);
        port.follow(Arc::new(move |found| {
            let Some(shared) = session.upgrade() else { return };
            if let Err(error) = hub::arrange(&shared, found) {
                marks::not_mounted(&error);
            }
        }));
        *locked(&self.shared.hub) = Some(port);
    }

    /// Takes the device under `role` out; its index stays the role's.
    pub fn unmount(&self, role: &str) {
        self.shared.devices.unmount(role);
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

    /// The store the tapes are written to, for the timeline to read.
    pub fn captures(&self) -> Captures {
        self.shared.tapes().captures().clone()
    }

    /// How many times the tapes moved to another store, as a project opened, saved under a new name or closed: a
    /// reader of [Self::captures] reads it again when this moves. Takes no lock.
    pub fn stores(&self) -> u64 {
        self.shared.stores.load(Ordering::Acquire)
    }

    /// Keeps the saved layouts in `folders`, and confines an agent's layout files to its layouts folder.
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

/// Mounts `backend` under `role`, each call that acts landing on the Who track: see [Commands::mount].
fn mount(shared: &Arc<Shared>, role: &str, backend: Arc<dyn MountBackend>) -> Result<u32, MountError> {
    let mounted = shared.devices.mount(role, acting(shared, role, backend));
    sources::follow(shared);
    mounted
}

/// `backend` as the session mounts it under `role`.
fn acting(shared: &Arc<Shared>, role: &str, backend: Arc<dyn MountBackend>) -> Arc<dyn MountBackend> {
    Arc::new(acting::Acting::new(backend, Arc::downgrade(shared), role))
}

/// The connection a call came on, as the actors know it.
fn connection(cx: &CallContext) -> sw_actors::Connection {
    sw_actors::Connection(cx.connection.0)
}

/// [invalid_argument] as the answer of a command with errors of its own.
fn invalid<E>(arg: u8, reason: &str) -> CallError<E> {
    CallError::Common(invalid_argument(arg, reason))
}

/// Longest reason of a common error, in bytes.
const REASON_MAX: usize = 64;

/// The call does not fit the session's state, for `reason`, cut to the length a reason takes.
fn wrong_state<E>(reason: &str) -> CallError<E> {
    CallError::Common(CommonErrorOwned::WrongState { reason: DetailOwned::Text(detail(reason)) }.into())
}

/// Argument `arg` of the call (from 0) is invalid, for `reason`, cut to the length a reason takes.
fn invalid_argument(arg: u8, reason: &str) -> CommonCall {
    let arg = ww_si::Index::new(arg);
    CommonErrorOwned::InvalidArgument { arg, reason: DetailOwned::Text(detail(reason)) }.into()
}

/// `reason` as a common error holds it, cut to the length it takes.
fn detail(reason: &str) -> MaxLen<String, REASON_MAX> {
    MaxLen::new(cut(reason, REASON_MAX).to_owned()).expect("cut to REASON_MAX")
}

/// The start of `text` that fits `max` bytes, whole characters only.
fn cut(text: &str, max: usize) -> &str {
    let end = text.char_indices().map(|(at, c)| at + c.len_utf8()).take_while(|&end| end <= max).last();
    &text[..end.unwrap_or(0)]
}

/// The state behind `mutex`; a panic while another holder had it poisoned it, and this one panics too.
fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().expect("a panic while the state was held poisoned it")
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
