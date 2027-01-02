//! What the devices and their recordings need of the app that serves them.

use crate::keeper::Keeper;
use crate::lines::Lines;
use crate::state::bench::Bench;
use crate::state::inputs::Inputs;
#[cfg(not(target_arch = "wasm32"))]
use crate::state::takes::Takes;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use sw_actors::{Actors, ProjectKey};
use sw_api_types::SessionId;
use sw_devices::HubPort;
use sw_session::Tapes;
use sw_session_api::{ChangeKind, InputInfoOwned};
use sw_session_host::mounts::{Devices, Seated};
use sw_session_host::recorders::Recorders;
use sw_session_host::{Clock, Tasks};
use wire_weaver::CallContext;
use wire_weaver::call::Error;
use wire_weaver::slot::MountBackend;
use ww_si::Millis;

/// A session that records.
pub trait RecordedSession: sw_jobs::Host {
    /// Its number, never given twice.
    fn id(&self) -> SessionId;

    /// Its clock.
    fn clock(&self) -> &Arc<dyn Clock>;

    /// Where its work runs.
    fn tasks(&self) -> &Arc<dyn Tasks>;

    /// The flag that tells, without a lock, whether a recording runs.
    fn recording(&self) -> &Arc<AtomicBool>;

    /// Runs `change` on the tapes, and notes what it changed of them.
    fn change_tapes<T>(&self, change: impl FnOnce(&mut Tapes) -> T) -> T;

    /// Checks that it still holds `project`. Takes no lock, as the caller may hold the tapes.
    ///
    /// # Errors
    ///
    /// When the project closed.
    fn still_holds(&self, project: ProjectKey) -> Result<(), Error>;

    /// The sound cards' takes of the recording running (DEV-19).
    #[cfg(not(target_arch = "wasm32"))]
    fn takes(&self) -> &Takes;
}

/// What the devices and their recordings need of the app that serves them.
pub trait RecordHost: Send + Sync + 'static {
    /// The app's sessions.
    type Session: RecordedSession;

    /// Who calls, and which roles there are to grant.
    fn actors(&self) -> &Arc<Actors>;

    /// The app's clock.
    fn clock(&self) -> &Arc<dyn Clock>;

    /// Where work runs that belongs to no session.
    fn tasks(&self) -> &Arc<dyn Tasks>;

    /// The devices mounted under the roles.
    fn devices(&self) -> &Devices;

    /// The WireWeaver hub, once the app gave one.
    fn hub(&self) -> &Mutex<Option<Arc<dyn HubPort>>>;

    /// The roles, the project's labels of devices, and the devices last found.
    fn bench(&self) -> &Mutex<Bench>;

    /// What the inputs keep beside their devices (REC-15, REC-19).
    fn inputs(&self) -> &Inputs;

    /// What is remembered of each device over restarts and projects (REC-22).
    fn keeper(&self) -> &Keeper;

    /// The streams each session records.
    fn recorders(&self) -> &Mutex<Recorders>;

    /// The roles whose devices the gate saw other sessions record as it let run the call at `path` of the caller of `cx`, taken
    /// out; `None` for a call past no gate.
    fn saw_recorded(&self, cx: &CallContext, path: &str) -> Option<Vec<String>>;

    /// The line each UART port was last set to.
    fn lines(&self) -> &Arc<Lines>;

    /// The time between two reads of a converter's channels (ADC-1).
    fn adc_read_every(&self) -> Millis<u32>;

    /// The open sessions, oldest first.
    fn sessions(&self) -> Vec<Arc<Self::Session>>;

    /// The session the caller of `cx` acts on.
    ///
    /// # Errors
    ///
    /// When the caller has none.
    fn session_of(&self, cx: &CallContext) -> Result<Arc<Self::Session>, Error>;

    /// The project the caller of `cx` works in, and its session.
    ///
    /// # Errors
    ///
    /// When that project closed, or the caller has none.
    fn fixed_of(&self, cx: &CallContext) -> Result<(ProjectKey, Arc<Self::Session>), Error>;

    /// The register map `id` as the library has it for the caller of `cx`: of its project, of this PC or of the app
    /// (I2C-5). Files are read off the caller's thread.
    ///
    /// # Errors
    ///
    /// Why there is none, in words.
    fn regmap(self: &Arc<Self>, cx: &CallContext, id: String) -> impl Future<Output = Result<sw_regmap::ChipMap, String>> + Send;

    /// The inputs outside the devices, such as the cameras of this PC (CAM-4), each with its name. It opens none.
    fn outside_inputs(self: &Arc<Self>) -> impl Future<Output = Vec<(InputInfoOwned, String)>> + Send;

    /// Notes that `what` changed, in the feed of every session.
    fn note(&self, what: ChangeKind);

    /// `backend`, a device or a slot of one, as the app mounts it as `seated`: its calls leave their acts.
    fn mounted(self: &Arc<Self>, backend: Arc<dyn MountBackend>, seated: Seated<'_>) -> Arc<dyn MountBackend>;
}
