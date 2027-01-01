//! What the devices and their recordings need of the process, and what the app reads of them.

use crate::process::Process;
use crate::state::Session;
use crate::working::{Fixed, PROJECT_CLOSED, denied, within};
use crate::{Commands, acting};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use sw_actors::{Actors, ProjectKey};
use sw_api_types::{SessionId, TapeRun};
use sw_capture_api::{CaptureError, RecordErrorOwned, RecordSpecOwned, RecordStartedOwned};
use sw_devices::{HubPort, KeptInput};
use sw_recording::hub::Bench;
use sw_recording::keeper::Keeper;
use sw_recording::lines::Lines;
#[cfg(not(target_arch = "wasm32"))]
use sw_recording::sound_take::Takes;
use sw_recording::sources::Inputs;
use sw_recording::waiting::WaitingLane;
use sw_recording::{RecordHost, RecordedSession};
use sw_session::Tapes;
use sw_session_api::{ChangeKind, InputInfoOwned};
use sw_session_host::calls::connection;
use sw_session_host::lock::locked;
use sw_session_host::mounts::{Devices, Seated};
use sw_session_host::recorders::Recorders;
use sw_session_host::{Clock, Tasks};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use wire_weaver::slot::MountBackend;
use ww_si::Millis;

impl RecordedSession for Session {
    fn id(&self) -> SessionId {
        self.id
    }

    fn clock(&self) -> &Arc<dyn Clock> {
        &self.clock
    }

    fn tasks(&self) -> &Arc<dyn Tasks> {
        &self.tasks
    }

    fn recording(&self) -> &Arc<AtomicBool> {
        Self::recording(self)
    }

    fn change_tapes<T>(&self, change: impl FnOnce(&mut Tapes) -> T) -> T {
        Self::change_tapes(self, change)
    }

    fn still_holds(&self, project: ProjectKey) -> Result<(), Error> {
        if self.key() == project {
            Ok(())
        } else {
            Err(denied(PROJECT_CLOSED))
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn takes(&self) -> &Takes {
        &self.takes
    }
}

impl RecordHost for Process {
    type Session = Session;

    fn actors(&self) -> &Arc<Actors> {
        &self.actors
    }

    fn clock(&self) -> &Arc<dyn Clock> {
        &self.clock
    }

    fn tasks(&self) -> &Arc<dyn Tasks> {
        &self.tasks
    }

    fn devices(&self) -> &Devices {
        &self.devices
    }

    fn hub(&self) -> &Mutex<Option<Arc<dyn HubPort>>> {
        &self.hub
    }

    fn bench(&self) -> &Mutex<Bench> {
        &self.roles
    }

    fn inputs(&self) -> &Inputs {
        &self.inputs
    }

    fn keeper(&self) -> &Keeper {
        &self.keeper
    }

    fn recorders(&self) -> &Mutex<Recorders> {
        &self.recorders
    }

    fn lines(&self) -> &Arc<Lines> {
        &self.lines
    }

    fn adc_read_every(&self) -> Millis<u32> {
        locked(&self.tape_settings).adc_read_every
    }

    fn sessions(&self) -> Vec<Arc<Session>> {
        Self::sessions(self)
    }

    fn session_of(&self, cx: &CallContext) -> Result<Arc<Session>, Error> {
        Self::session(self, cx)
    }

    fn fixed_of(&self, cx: &CallContext) -> Result<(ProjectKey, Arc<Session>), Error> {
        Self::fixed(self, cx)
    }

    async fn regmap(self: &Arc<Self>, cx: &CallContext, id: String) -> Result<sw_regmap::ChipMap, String> {
        sw_library::regmaps::whole(self, cx, id).await.map_err(|why| why.to_string())
    }

    fn note(&self, what: ChangeKind) {
        Self::note(self, what);
    }

    async fn outside_inputs(self: &Arc<Self>) -> Vec<(InputInfoOwned, String)> {
        crate::camera_inputs::as_inputs(self).await
    }

    fn mounted(self: &Arc<Self>, backend: Arc<dyn MountBackend>, seated: Seated<'_>) -> Arc<dyn MountBackend> {
        acting::around(backend, self, seated)
    }
}

/// Records what `spec` asks for in the caller's project: see [sw_recording::record::record].
pub(crate) async fn record(
    process: &Arc<Process>,
    cx: &CallContext,
    spec: RecordSpecOwned,
) -> Result<RecordStartedOwned, CallError<RecordErrorOwned>> {
    let of = process.fixed(cx)?;
    // noted before anything is waited for: a Stop meanwhile means these sources too
    let joined = sw_recording::record::running(&*of.1);
    let (spec, cameras) = crate::camera_record::split(spec);
    let cameras = crate::camera_record::Wanted::of(process, cx, cameras)?;
    let held = crate::session::HeldBefore::of(&of.1).await;
    let started = match (cameras, spec) {
        (None, Some(spec)) => within(&of, record_devices(process, cx, &of, (spec, joined))).await?,
        (Some(cameras), spec) => within(&of, cameras.record(cx, &of, (spec, joined))).await?,
        (None, None) => return Err(CallError::Api(CaptureError::NoSources.into())),
    };
    sw_script_track::recording(process, &of.1, connection(cx), true);
    held.attach_new(process, cx, &of.1).await;
    Ok(started)
}

/// Records what `spec` names of the devices in `of`, the caller's project, in which `joined` recorded as the caller asked.
pub(crate) async fn record_devices(
    process: &Arc<Process>,
    cx: &CallContext,
    of: &Fixed,
    (spec, joined): (RecordSpecOwned, Option<TapeRun>),
) -> Result<RecordStartedOwned, CallError<RecordErrorOwned>> {
    // a sound card listed but not open yet is opened for its recording
    let asked = sw_recording::record::Asked::joining(spec, joined);
    let asked = sw_recording::record::connect(process, cx, asked).await;
    sw_recording::record::record(process, cx, of, asked).await
}

impl Commands {
    /// The lanes of the session shown whose recording waits for its device.
    pub fn waiting_lanes(&self) -> Vec<WaitingLane> {
        let waits = self.process.inputs.away();
        if waits.is_empty() {
            return Vec::new();
        }
        sw_recording::waiting::lanes_of(self.shown().id, waits)
    }

    /// What the app remembers of each device, for the parts of the app that keep something there.
    pub fn keeper(&self) -> Keeper {
        self.process.keeper.clone()
    }

    /// What is remembered of every device, by its key.
    pub fn remembered(&self) -> std::collections::BTreeMap<String, KeptInput> {
        self.process.keeper.all()
    }

    /// Keeps what is remembered of the devices in `file`, and names the devices as it says.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn remember_in(&self, file: std::path::PathBuf) {
        self.process.keeper.keep_in(file);
        let names = self.remembered().into_iter().filter_map(|(key, input)| Some((key, input.name?)));
        sw_recording::hub::name(&*self.process, names.collect());
    }
}
