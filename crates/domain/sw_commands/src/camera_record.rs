//! The cameras of a `capture.record`: recorded beside what it names of the devices, in the same recording (CAM-4).

use crate::camera_leave::{self, RECORD};
use crate::process::Process;
use crate::working::Fixed;
use std::sync::Arc;
use sw_api_types::{SourceRefOwned, TapeRun};
use sw_camera_api::is_camera;
use sw_camera_in::Leave;
use sw_capture_api::{RecordErrorOwned, RecordOntoOwned, RecordSpecOwned, RecordStartedOwned, RefusalOwned, RefusedSourceOwned};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;

/// `spec` without the cameras it names, and those. The first is `None` where it names nothing else. All sources, which `spec`
/// means by naming none, are those of the devices: a camera is recorded only when it is named.
pub(crate) fn split(spec: RecordSpecOwned) -> (Option<RecordSpecOwned>, (Vec<SourceRefOwned>, RecordOntoOwned)) {
    let RecordSpecOwned { sources, onto } = spec;
    let Some(sources) = sources else {
        return (Some(RecordSpecOwned { sources: None, onto: onto.clone() }), (Vec::new(), onto));
    };
    let (mut cameras, others): (Vec<_>, Vec<_>) = sources
        .into_inner()
        .into_iter()
        .partition(|source| is_camera(source.role.0.as_str(), source.path.as_str()));
    cameras.sort_by(|a, b| a.role.0.as_str().cmp(b.role.0.as_str()));
    cameras.dedup();
    // naming nothing at all is answered as ever
    let has_others = !others.is_empty() || cameras.is_empty();
    let sources = Some(MaxLen::new(others).expect("no more than were asked for"));
    (has_others.then(|| RecordSpecOwned { sources, onto: onto.clone() }), (cameras, onto))
}

/// The cameras to record, each with the leave to open it.
pub(crate) struct Wanted<'a> {
    process: &'a Arc<Process>,
    cameras: Vec<(SourceRefOwned, Leave)>,
    onto: RecordOntoOwned,
}

impl<'a> Wanted<'a> {
    /// The `cameras` the caller of `cx` may open; `None` without any.
    ///
    /// # Errors
    ///
    /// No person allowed this: nothing is recorded then, of the devices either.
    pub(crate) fn of(
        process: &'a Arc<Process>,
        cx: &CallContext,
        (cameras, onto): (Vec<SourceRefOwned>, RecordOntoOwned),
    ) -> Result<Option<Self>, Error> {
        if cameras.is_empty() {
            return Ok(None);
        }
        let leaves = camera_leave::let_open(process, cx, (RECORD, &cameras))?;
        Ok(Some(Self {
            process,
            cameras: cameras.into_iter().zip(leaves).collect(),
            onto,
        }))
    }

    /// Records what `spec` names of the devices in `of`, then the cameras beside it. What does not open is left out and told.
    pub(crate) async fn record(
        self,
        cx: &CallContext,
        of: &Fixed,
        spec: Option<RecordSpecOwned>,
    ) -> Result<RecordStartedOwned, CallError<RecordErrorOwned>> {
        let Self { process, cameras, mut onto } = self;
        let (mut at, mut refused) = (None, Vec::new());
        if let Some(spec) = spec {
            match crate::record_host::record_devices(process, cx, of, spec).await {
                Ok(started) => {
                    at = Some(started.at());
                    refused = started.refused.into_inner();
                }
                Err(CallError::Api(RecordErrorOwned::NoneOpened { refused: none })) => refused = none.into_inner(),
                Err(error) => return Err(error),
            }
        }
        for (source, leave) in cameras {
            if at.is_some() {
                onto = RecordOntoOwned::Gathering;
            }
            match one(process, of, (source.clone(), leave, onto.clone())).await? {
                Ok(run) => at = at.or(Some(run)),
                Err(why) => refused.push(RefusedSourceOwned { source, why: RefusalOwned::Other { why: sw_camera::cut(&why) } }),
            }
        }
        let refused = MaxLen::new(refused).expect("no more than were asked for");
        match at {
            Some(TapeRun { tape, run }) => Ok(RecordStartedOwned { tape, run, refused }),
            None => Err(CallError::Api(RecordErrorOwned::NoneOpened { refused })),
        }
    }
}

/// Records the camera of `source` in `of`; the inner error says why it does not open.
#[cfg(not(target_arch = "wasm32"))]
async fn one(
    process: &Arc<Process>,
    of: &Fixed,
    (source, leave, onto): (SourceRefOwned, Leave, RecordOntoOwned),
) -> Result<Result<TapeRun, String>, Error> {
    let session = &of.1;
    // one that this project records already is left as it is
    if sw_recording::record::recorded(&**session).contains(&source)
        && let Some((run, _)) = session.tapes().recording()
    {
        return Ok(Ok(run));
    }
    let (of, process) = (of.clone(), Arc::clone(process));
    let tasks = Arc::clone(&process.tasks);
    let begun = move || {
        let set_up = crate::camera_inputs::chosen(&process, source.role.0.as_str());
        let into = sw_camera_in::Of {
            process: &process,
            project: &of,
            onto,
            room: room(&process, &of.1),
        };
        process.cameras.record_in(into, (leave, &source, set_up)).map_err(|error| error.to_string())
    };
    sw_session_host::host::blocking(&*tasks, "sw-camera-begins", begun).await
}

/// The browser records no camera.
#[cfg(target_arch = "wasm32")]
async fn one(
    process: &Arc<Process>,
    _of: &Fixed,
    (source, _leave, _onto): (SourceRefOwned, Leave, RecordOntoOwned),
) -> Result<Result<TapeRun, String>, Error> {
    let refused = process.cameras.input(&source, sw_camera_api::CameraSetUp::default());
    Ok(Err(refused
        .err()
        .map_or_else(|| "The web version records no camera.".to_owned(), |error| error.to_string())))
}

/// Whether the disk of `session` has the space left that the setting `data.keep_free` keeps: at that limit the camera stops
/// first, and the signals go on. A disk that does not tell has it.
#[cfg(not(target_arch = "wasm32"))]
fn room(process: &Process, session: &Arc<crate::state::Session>) -> sw_camera_in::Room {
    let (settings, session) = (Arc::clone(&process.settings), Arc::downgrade(session));
    Arc::new(move || {
        session.upgrade().is_some_and(|session| {
            let keep = sw_session_host::lock::locked(&settings).settings_of(session.id).data.keep_free;
            crate::disk_left::free(&session).is_none_or(|free| free.get() >= keep.get())
        })
    })
}
