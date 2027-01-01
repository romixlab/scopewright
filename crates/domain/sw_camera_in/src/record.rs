//! A camera in the recording of a session.

use crate::{Cameras, Leave, Room, STOP_WITHIN_MAX};
use std::sync::Arc;
use sw_actors::ProjectKey;
use sw_api_types::{SourceRefOwned, TapeRun};
use sw_camera_api::{CameraErrorOwned, CameraSetUp};
use sw_capture_api::{CaptureError, RecordOntoOwned};
use sw_recording::RecordHost;
use sw_recording::outside::{OutsideTake, begin};
use sw_take::TakeStop;
use wire_weaver::call::{CallError, Error};

/// The recording of a camera, as its session holds it. Dropping it ends it.
struct Take(TakeStop);

impl OutsideTake for Take {
    fn ask_stop(&self) {
        self.0.ask_stop();
    }

    fn stop(self: Box<Self>) {
        self.0.stop_within(STOP_WITHIN_MAX);
    }
}

/// Where a camera is recorded: the app, and the caller's project and its session.
pub struct Of<'a, H: RecordHost> {
    /// The app.
    pub process: &'a Arc<H>,
    /// The project and its session.
    pub project: &'a (ProjectKey, Arc<H::Session>),
    /// The tape it goes onto, unless it joins the recording that runs.
    pub onto: RecordOntoOwned,
    /// The run that recorded when it was asked for: once a Stop ended that, the camera does not begin another one.
    pub joined: Option<TapeRun>,
    /// Whether the disk has room for a camera.
    pub room: Room,
}

impl Cameras {
    /// Records the camera of `source`, set up as `set_up`, in the recording of a session: joins the one that runs, or starts one.
    /// It may wait for the camera.
    ///
    /// # Errors
    ///
    /// The recording refuses it, or the camera does not open: nothing of it is recorded then.
    pub fn record_in<H: RecordHost>(
        &self,
        of: Of<'_, H>,
        (leave, source, set_up): (Leave, &SourceRefOwned, CameraSetUp),
    ) -> Result<TapeRun, NotRecorded> {
        let camera = self.input(source, set_up).map_err(NotRecorded::Camera)?;
        let mut refused = None;
        let Of { process, project, onto, joined, room } = of;
        let begun = begin(process, project, (source.clone(), camera.name.as_str(), (onto, joined)), |place| {
            let begun = self.record((leave, source, set_up), (Box::new(place), room));
            let stop = begun.map_err(|error| {
                let told = Error::unavailable(error.to_string());
                refused = Some(error);
                told
            })?;
            Ok(Box::new(Take(stop)) as Box<dyn OutsideTake>)
        });
        begun.map_err(|error| refused.map_or(NotRecorded::Recording(error), NotRecorded::Camera))
    }
}

/// Why a camera is not recorded.
#[derive(Debug)]
pub enum NotRecorded {
    /// There is no such camera, or it does not open.
    Camera(CameraErrorOwned),
    /// The recording of the session refuses it.
    Recording(CallError<CaptureError>),
}

impl core::fmt::Display for NotRecorded {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Camera(error) => write!(f, "{error}"),
            Self::Recording(error) => write!(f, "{error}"),
        }
    }
}

impl core::error::Error for NotRecorded {}
