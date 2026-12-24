//! The calls of the export window, on the window's connection as the person at it.

use crate::layers::Below;
use crate::settings::GroupForm;
use eventfull_module_api::is_own_group;
use sw_api::Caller;
use sw_api::sw_session_api::{
    EXPORT_FORMAT_ID_MAX, EXPORT_SETTINGS_MAX, ExportDefaultsOwned, ExportFormatOwned, ExportOfferOwned, ExportPreviewOwned,
    ExportTargetOwned, ExportWhatOwned, FilePathOwned, JobId, JobInfoOwned, PROJECT_PATH_MAX, SessionError,
};
use sw_api_types::TrackId;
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
    /// The settings that go before the project's and the program's, as the commands take them.
    pub(crate) settings: String,
}

/// What the window reads once: the formats, what of the track goes to which, and the settings under those of the export.
pub(crate) struct Loaded {
    /// The formats.
    pub(crate) formats: Vec<ExportFormatOwned>,
    /// What of the track goes to which format.
    pub(crate) offers: Vec<ExportOfferOwned>,
    /// The settings of the modules, the program and the project.
    pub(crate) below: Below,
    /// The settings groups of the modules, each with its fields.
    pub(crate) groups: Vec<GroupForm>,
}

/// How a start was answered.
pub(crate) enum Started {
    /// The job that writes the file.
    Job(JobId),
    /// These files are there already: nothing was started.
    Exists(Vec<String>),
}

/// What an export does with files that are there already.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Replace {
    /// It asks first.
    Ask,
    /// It writes over the one at its path, which the system's dialog asked about, and asks about others beside it.
    Chosen,
    /// It writes over all: the person saw their names.
    All,
}

/// Reads the formats, what of `track` they take, and the settings.
pub(crate) async fn load(api: Caller, track: Option<TrackId>) -> Result<Loaded, Failed> {
    let cx = api.cx();
    let formats = api.session().exports().formats(&cx).await?.into_inner();
    let offers = match track {
        Some(track) => api.session().exports().offers(&cx, track).await?.into_inner(),
        None => Vec::new(),
    };
    let below = below(&api.session().exports().defaults(&cx).await?)?;
    let groups = groups(&api).await?;
    Ok(Loaded { formats, offers, below, groups })
}

/// The settings groups of the modules, one that several share once. A group whose model does not come says why in place
/// of its fields.
async fn groups(api: &Caller) -> Result<Vec<GroupForm>, Failed> {
    let cx = api.cx();
    let modules = api.session().exports().modules(&cx).await?.into_inner();
    let mut groups: Vec<GroupForm> = Vec::new();
    for group in modules.iter().flat_map(|module| module.groups.iter()) {
        let id = group.id.as_str();
        if groups.iter().any(|known| known.id == id) {
            continue;
        }
        let model = api.session().exports().group_model(&cx, group.id.clone()).await;
        let model = model.map_err(|error| Failed::from(error).to_string());
        let shared = !modules.iter().any(|module| is_own_group(module.id.as_str(), id));
        let names = (id.to_owned(), group.label.as_str().to_owned());
        groups.push(GroupForm::new(names, shared, model.as_ref().map(|bytes| bytes.as_slice()).map_err(Clone::clone)));
    }
    Ok(groups)
}

/// Keeps `settings` as the project's own, then reads the settings again.
pub(crate) async fn keep(api: Caller, settings: String) -> Result<Below, Failed> {
    let cx = api.cx();
    api.session().exports().set_project_settings(&cx, given(settings)?).await?;
    below(&api.session().exports().defaults(&cx).await?)
}

/// The layers of `defaults`.
fn below(defaults: &ExportDefaultsOwned) -> Result<Below, Failed> {
    Below::read(defaults).map_err(|e| Failed::new(format!("the settings of exports do not read: {e}")))
}

/// The first rows of `order`.
pub(crate) async fn preview(api: Caller, order: Order) -> Result<ExportPreviewOwned, Failed> {
    let format = format_id(order.format)?;
    let previewed = api.session().exports().preview(&api.cx(), order.what, format, given(order.settings)?).await;
    Ok(previewed?)
}

/// Whether the file the person chose is the only one of `targets` that exists. One beside it is refused, and the person
/// asked.
fn only_first(targets: &[ExportTargetOwned]) -> bool {
    matches!(targets, [first, others @ ..] if first.exists && !others.iter().any(|other| other.exists))
}

/// Starts the job that writes `order` to `path`; `replace` says what becomes of files already there.
pub(crate) async fn start(api: Caller, order: Order, (path, replace): (String, Replace)) -> Result<Started, Failed> {
    let format = format_id(order.format)?;
    let settings = given(order.settings)?;
    let path = MaxLen::<String, PROJECT_PATH_MAX>::new(path)
        .map_err(|e| Failed::new(format!("a path is at most {PROJECT_PATH_MAX} bytes: {e}")))?;
    let path = FilePathOwned(path);
    let (cx, what) = (api.cx(), order.what);
    let over = match replace {
        Replace::Ask => false,
        Replace::All => true,
        Replace::Chosen => {
            let targets = api
                .session()
                .exports()
                .targets(&cx, what.clone(), format.clone(), settings.clone(), path.clone())
                .await?;
            only_first(&targets)
        }
    };
    let started = api
        .session()
        .exports()
        .start(&cx, what.clone(), format.clone(), settings.clone(), path.clone(), over)
        .await;
    match started {
        Ok(job) => Ok(Started::Job(job)),
        Err(CallError::Api(SessionError::Exists)) => {
            let targets = api.session().exports().targets(&cx, what, format, settings, path).await?;
            let there = targets.iter().filter(|target| target.exists);
            Ok(Started::Exists(there.map(|target| target.path.0.as_str().to_owned()).collect()))
        }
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
    copy_with(api, what, String::new())
}

/// [copy] with the settings of one export before the others.
pub(crate) fn copy_with(api: &Api, what: ExportWhatOwned, settings: String) -> Promise<String, Failed> {
    sw_panels::spawn(api, TASK, move |caller| async move {
        let text = caller.session().exports().text(&caller.cx(), what, given(settings)?).await?;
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

/// `settings` as the commands take them.
fn given(settings: String) -> Result<MaxLen<String, EXPORT_SETTINGS_MAX>, Failed> {
    MaxLen::new(settings).map_err(|e| Failed::new(format!("the settings are too long: {e}")))
}
