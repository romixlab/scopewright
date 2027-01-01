//! The cameras of this PC as inputs: listed, previewed, set up and closed (CAM-4). [crate::camera_leave] decides who may open one.

use crate::camera_leave::{self, OFFERS, PREVIEW};
use crate::process::Process;
use std::sync::Arc;
use sw_api_types::SourceRefOwned;
use sw_camera::Reply;
use sw_camera_api::{CameraErrorOwned, CameraInputOwned, CameraInputsOwned, CameraSetUp, CameraState, is_camera};
use sw_camera_in::{CameraPicture, Cameras};
use sw_session_api::{ChangeKind, InputInfoOwned, SourceInfoOwned};
use sw_session_host::host::blocking;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};

/// The name of the work that asks the system for the cameras, and of the one that opens or closes one.
const TASK: &str = "sw-cameras";
/// Why an agent does not close a camera.
#[cfg(not(target_arch = "wasm32"))]
const OF_ANOTHER: &str = "Another project records this camera. The person can close it.";

/// What a command opens a camera for.
#[derive(Clone, Copy)]
pub(crate) enum Opening {
    /// Its sizes and rates.
    Offers,
    /// Its newest frames.
    Preview,
}

/// What the person chose for the camera under `role`.
pub(crate) fn chosen(process: &Process, role: &str) -> CameraSetUp {
    process.keeper.of(role).camera.unwrap_or_default()
}

/// What `work` with the cameras answers, on a thread that may wait.
async fn with<T: Send + 'static>(
    process: &Arc<Process>,
    work: impl FnOnce(&Arc<Process>, &Cameras) -> T + Send + 'static,
) -> Result<T, Error> {
    let of = Arc::clone(process);
    blocking(&*process.tasks, TASK, move || work(&of, &of.cameras)).await
}

/// The cameras of this PC. It opens none.
pub(crate) async fn inputs(process: &Arc<Process>) -> Reply<CameraInputsOwned> {
    Ok(with(process, |process, cameras| cameras.inputs(|role| chosen(process, role))).await?)
}

/// Opens the camera of `source`, where the caller of `cx` may, and tells how it stands.
pub(crate) async fn open(process: &Arc<Process>, cx: &CallContext, (what, source): (Opening, SourceRefOwned)) -> Reply<CameraInputOwned> {
    let path = match what {
        Opening::Offers => OFFERS,
        Opening::Preview => PREVIEW,
    };
    let leaves = camera_leave::let_open(process, cx, (path, core::slice::from_ref(&source)))?;
    if !is_camera(source.role.0.as_str(), source.path.as_str()) {
        return Err(CallError::Api(CameraErrorOwned::NoSuchCamera));
    }
    let told = with(process, move |process, cameras| {
        let set_up = chosen(process, source.role.0.as_str());
        for leave in &leaves {
            match what {
                Opening::Offers => cameras.ask_offers(leave, &source)?,
                Opening::Preview => cameras.preview(leave, &source, set_up)?,
            }
        }
        cameras.input(&source, set_up)
    })
    .await?;
    process.note(ChangeKind::Sources);
    told.map_err(CallError::Api)
}

/// Ends the preview of the camera of `source`.
pub(crate) async fn end_preview(process: &Arc<Process>, source: SourceRefOwned) -> Reply<()> {
    let ended = with(process, move |_, cameras| cameras.end_preview(&source)).await?;
    process.note(ChangeKind::Sources);
    ended.map_err(CallError::Api)
}

/// Closes the camera of `source`: its recording and its preview end. Only a person closes one that another project records.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) async fn close(process: &Arc<Process>, cx: &CallContext, source: SourceRefOwned) -> Reply<()> {
    let own = process.session(cx)?;
    let is_person = process.is_person(sw_session_host::calls::connection(cx));
    let closed = with(process, move |process, cameras| {
        let records = |session: &Arc<crate::state::Session>| sw_recording::record::recorded(&**session).contains(&source);
        let mut recording: Vec<_> = process.sessions().into_iter().filter(records).collect();
        if !is_person && recording.iter().any(|session| session.id != own.id) {
            return Err(CameraErrorOwned::Refused { why: sw_camera::cut(OF_ANOTHER) });
        }
        for session in recording.drain(..) {
            sw_recording::outside::end(&**process, &session, &source);
        }
        cameras.end_preview(&source)
    })
    .await?;
    process.note(ChangeKind::Sources);
    closed.map_err(CallError::Api)
}

/// The browser opens no camera, so it has none to close.
#[cfg(target_arch = "wasm32")]
pub(crate) async fn close(process: &Arc<Process>, _cx: &CallContext, source: SourceRefOwned) -> Reply<()> {
    end_preview(process, source).await
}

/// Keeps `set_up` for the camera of `source`, which is closed.
pub(crate) async fn set_up(process: &Arc<Process>, source: SourceRefOwned, set_up: CameraSetUp) -> Reply<()> {
    let role = source.role.0.to_string();
    with(process, move |_, cameras| cameras.may_set_up(&source)).await?.map_err(CallError::Api)?;
    process.keeper.change(&role, move |kept| kept.camera = Some(set_up));
    process.note(ChangeKind::Sources);
    Ok(())
}

/// The cameras as inputs of a session, each with its name. It opens none.
pub(crate) async fn as_inputs(process: &Arc<Process>) -> Vec<(InputInfoOwned, String)> {
    // without a thread there is no camera to use either
    let told = with(process, |process, cameras| {
        let mut inputs = cameras.as_inputs();
        for (input, _) in &mut inputs {
            input.when_back = process.inputs.when_back(input.source.role.0.as_str());
        }
        inputs
    });
    told.await.unwrap_or_default()
}

/// The cameras as sources of a session, but those that `listed` has.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) async fn as_sources(process: &Arc<Process>, listed: &[SourceInfoOwned]) -> Vec<SourceInfoOwned> {
    use sw_session_api::InputState;
    let inputs = as_inputs(process).await.into_iter();
    let new = inputs.filter(|(input, _)| listed.iter().all(|listed| listed.source != input.source));
    new.map(|(input, name)| {
        let is_live = matches!(input.state, InputState::Listening | InputState::Recording);
        sw_recording::outside::outside_source(input.source, &name, is_live)
    })
    .collect()
}

/// The browser has no camera.
#[cfg(target_arch = "wasm32")]
pub(crate) async fn as_sources(_process: &Arc<Process>, _listed: &[SourceInfoOwned]) -> Vec<SourceInfoOwned> {
    Vec::new()
}

impl crate::commands::Commands {
    /// Uses the cameras of this PC from now on, for the app itself. It opens none (CAM-4).
    pub fn use_cameras(&self) {
        self.process.cameras.use_this_pc();
    }

    /// The cameras that are open now, each with its source, its name and how it stands: the bottom bar shows them.
    pub fn open_cameras(&self) -> Vec<(SourceRefOwned, String, CameraState)> {
        self.process.cameras.open()
    }

    /// The newest frame of the camera of `source` while it is previewed: for the window of the person alone, so no command
    /// gives it.
    pub fn camera_picture(&self, source: &SourceRefOwned) -> Option<CameraPicture> {
        self.process.cameras.picture(source)
    }

    /// Has the cameras of `pc` in the place of this PC's, for a test.
    #[cfg(feature = "test-support")]
    pub fn use_cameras_of(&self, pc: Arc<dyn sw_camera_in::Pc>) {
        self.process.cameras.use_instead(pc);
    }
}
