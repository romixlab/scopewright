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
mod devices;
mod gate;
mod held;
mod root;
mod unserved;

pub use actors::ActorsArea;
pub use devices::{DEVICES_MAX, KEY_WATCHERS_MAX, MountError};
pub use gate::{BINDINGS_MAX, Gate};
pub use unserved::Unserved;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use sw_actors::Actors;
use sw_api_types::{ActViewOwned, SessionTime};
use sw_session::Tapes;
use wire_weaver::authorize::Authorized;
use wire_weaver::call::BoxFuture;
use wire_weaver::slot::MountBackend;
use ww_self::ApiBundleOwned;

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_capture as _;
use sw_decode as _;
use sw_devices as _;
use sw_layouts as _;

/// The session's clock, given to [Commands] so tests run on a clock of their own.
pub trait Clock: Send + Sync {
    /// The session time now.
    fn now(&self) -> SessionTime;

    /// A future that is ready once the session time reaches `at`.
    fn sleep_until(&self, at: SessionTime) -> BoxFuture<'static, ()>;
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
    tapes: Mutex<Tapes>,
    devices: devices::Devices,
    bindings: Mutex<gate::Bindings>,
    /// Acts that could not be written because the tapes were full.
    unrecorded: AtomicU64,
}

impl Shared {
    fn tapes(&self) -> MutexGuard<'_, Tapes> {
        locked(&self.tapes)
    }

    /// Writes `act` on the Who track of the current tape, opening a bench tape outside a recording.
    fn record(&self, act: ActViewOwned) {
        // A full set of tapes keeps the act off the track; the session shows the tape limit, not each act.
        if self.tapes().record_act(act).is_err() {
            self.unrecorded.fetch_add(1, Ordering::Relaxed);
        }
    }
}

impl Commands {
    /// The command API over `actors`, on `clock`, its tapes in the record `record`.
    pub fn new(actors: Arc<Actors>, clock: Arc<dyn Clock>, record: [u8; 16]) -> Self {
        let shared = Shared {
            actors,
            clock,
            tapes: Mutex::new(Tapes::new(record)),
            devices: devices::Devices::default(),
            bindings: Mutex::new(gate::Bindings::default()),
            unrecorded: AtomicU64::new(0),
        };
        Self { shared: Arc::new(shared) }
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
        let acting = acting::Acting::new(backend, Arc::downgrade(&self.shared), role);
        self.shared.devices.mount(role, Arc::new(acting))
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

    /// Acts that could not be written because the tapes were full.
    pub fn unrecorded(&self) -> u64 {
        self.shared.unrecorded.load(Ordering::Relaxed)
    }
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
