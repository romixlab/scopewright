//! The calls of the export window, on the window's connection as the person at it.

use sw_api::Caller;
use sw_api::sw_session_api::{
    EXPORT_FORMAT_ID_MAX, ExportDefaults, ExportFormatOwned, ExportOfferOwned, ExportPreviewOwned, ExportWhatOwned, FilePathOwned, JobId,
    JobInfoOwned, PROJECT_PATH_MAX, SessionError,
};
use sw_api_types::TrackId;
use sw_items::export::ExportSettings;
use sw_panels::{Api, Failed};
use ve_basics::calls::im_promise::{Failure, Promise};
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;

/// The name of the window's calls on the runtime.
pub(crate) const TASK: &str = "sw-export";

/// An export as the commands take it: what, the id of the format, and the settings of this export.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Order {
    /// What is exported.
    pub(crate) what: ExportWhatOwned,
    /// The id of the format.
    pub(crate) format: String,
    /// The settings that go before the project's and the program's.
    pub(crate) settings: ExportSettings,
}

/// What the window reads once: the formats, what of the track goes to which, and the settings under those of the export.
pub(crate) struct Loaded {
    /// The formats.
    pub(crate) formats: Vec<ExportFormatOwned>,
    /// What of the track goes to which format.
    pub(crate) offers: Vec<ExportOfferOwned>,
    /// The program's settings and the project's.
    pub(crate) defaults: ExportDefaults,
}

/// How a start was answered.
pub(crate) enum Started {
    /// The job that writes the file.
    Job(JobId),
    /// A file is there already: nothing was started.
    Exists,
}

/// Reads the formats, what of `track` they take, and the settings.
pub(crate) async fn load(api: Caller, track: Option<TrackId>) -> Result<Loaded, Failed> {
    let cx = api.cx();
    let formats = api.session().exports().formats(&cx).await?.into_inner();
    let offers = match track {
        Some(track) => api.session().exports().offers(&cx, track).await?.into_inner(),
        None => Vec::new(),
    };
    let defaults = api.session().exports().defaults(&cx).await?;
    Ok(Loaded { formats, offers, defaults })
}

/// Keeps `settings` as the project's own, then reads the settings again.
pub(crate) async fn keep(api: Caller, settings: ExportSettings) -> Result<ExportDefaults, Failed> {
    let cx = api.cx();
    api.session().exports().set_project_settings(&cx, settings).await?;
    Ok(api.session().exports().defaults(&cx).await?)
}

/// The first rows of `order`.
pub(crate) async fn preview(api: Caller, order: Order) -> Result<ExportPreviewOwned, Failed> {
    let format = format_id(order.format)?;
    let previewed = api.session().exports().preview(&api.cx(), order.what, format, order.settings).await;
    Ok(previewed?)
}

/// Starts the job that writes `order` to `path`, over a file already there when `replace` says so.
pub(crate) async fn start(api: Caller, order: Order, (path, replace): (String, bool)) -> Result<Started, Failed> {
    let format = format_id(order.format)?;
    let path = MaxLen::<String, PROJECT_PATH_MAX>::new(path)
        .map_err(|e| Failed::new(format!("a path is at most {PROJECT_PATH_MAX} bytes: {e}")))?;
    let started = api
        .session()
        .exports()
        .start(&api.cx(), order.what, format, order.settings, FilePathOwned(path), replace)
        .await;
    match started {
        Ok(job) => Ok(Started::Job(job)),
        Err(CallError::Api(SessionError::Exists)) => Ok(Started::Exists),
        Err(error) => Err(error.into()),
    }
}

/// The job `job` as the session lists it.
pub(crate) async fn job(api: Caller, job: JobId) -> Result<JobInfoOwned, Failed> {
    Ok(api.session().jobs().one(&api.cx(), job).await?)
}

/// Asks `job` to stop.
pub(crate) async fn cancel(api: Caller, job: JobId) -> Result<(), Failed> {
    Ok(api.session().jobs().cancel(&api.cx(), job).await?)
}

/// `what` as text a spreadsheet pastes as cells, for the clipboard, written as the project and the program say.
pub fn copy(api: &Api, what: ExportWhatOwned) -> Promise<String, Failed> {
    copy_with(api, what, ExportSettings::default())
}

/// [copy] with the settings of one export before the others.
pub(crate) fn copy_with(api: &Api, what: ExportWhatOwned, settings: ExportSettings) -> Promise<String, Failed> {
    sw_panels::spawn(api, TASK, move |caller| async move {
        let text = caller.session().exports().text(&caller.cx(), what, settings).await?;
        Ok(text.into_inner())
    })
}

/// The answer of the call in `slot` once it came; the slot is empty then.
pub(crate) fn taken<T: Send + 'static>(slot: &mut Option<Promise<T, Failed>>) -> Option<Result<T, Failed>> {
    if slot.as_mut()?.is_waiting() {
        return None;
    }
    let answer = slot.take()?.take()?;
    Some(answer.map_err(|failure| match failure {
        Failure::Failed { error, .. } => error,
        other => Failed::new(other.to_string()),
    }))
}

/// `id` as the commands take it.
fn format_id(id: String) -> Result<MaxLen<String, EXPORT_FORMAT_ID_MAX>, Failed> {
    MaxLen::new(id).map_err(|e| Failed::new(format!("no such format: {e}")))
}
