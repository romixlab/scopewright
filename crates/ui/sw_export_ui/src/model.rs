//! The calls of the export window, on the window's connection as the person at it.

use crate::layers::Below;
use crate::settings::GroupForm;
use eventfull_export_picture::PictureFact;
use eventfull_module_api::is_own_group;
use sw_api::Caller;
use sw_api::sw_exports_api::{
    EXPORT_FORMAT_ID_MAX, EXPORT_SETTINGS_MAX, ExportDefaultsOwned, ExportFactOwned, ExportFormatOwned, ExportKind, ExportOfferOwned,
    ExportPreviewOwned, ExportTargetOwned, ExportWhatOwned, TableExportOwned,
};
use sw_api::sw_session_api::{FilePathOwned, JobId, JobInfoOwned, PROJECT_PATH_MAX, SessionError};
use sw_api_types::{DataPathOwned, TrackId};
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
    /// It would write these files, which the person did not agree to yet: nothing was started.
    Asks(Vec<ExportTargetOwned>),
}

/// What the person agreed to before an export starts.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Agreed {
    /// One new file at the path they typed.
    Nothing,
    /// The file at the path, over the one that was there when the system's dialog asked about it.
    Path,
    /// These files, over those shown as being there.
    Files(Vec<ExportTargetOwned>),
}

impl Agreed {
    /// Whether an export that writes `targets` needs no other question.
    fn covers(&self, targets: &[ExportTargetOwned]) -> bool {
        match self {
            Self::Nothing => targets.len() <= 1 && !targets.iter().any(|target| target.exists),
            Self::Path => targets.len() <= 1,
            Self::Files(seen) => {
                let is_seen = |target: &ExportTargetOwned| {
                    let known = seen.iter().find(|known| known.path.0 == target.path.0);
                    known.is_some_and(|known| known.exists || !target.exists)
                };
                targets.iter().all(is_seen)
            }
        }
    }
}

/// What the formats are asked about.
pub(crate) enum Asks {
    Track(TrackId),
    /// The table at this path of the project.
    Table(DataPathOwned),
    Nothing,
}

/// Reads the formats, what of `asks` they take, and the settings.
pub(crate) async fn load(api: Caller, asks: Asks) -> Result<Loaded, Failed> {
    let cx = api.cx();
    let formats = api.session().exports().formats(&cx).await?.into_inner();
    let offers = match asks {
        Asks::Track(track) => api.session().exports().offers(&cx, track).await?.into_inner(),
        Asks::Table(path) => api.session().exports().table_offers(&cx, path).await?.into_inner(),
        Asks::Nothing => Vec::new(),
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
        let names = (id.to_owned(), group.says_label.as_str().to_owned());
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

/// The arguments of an export that are the same for its files and its start: what, the format, the settings and the path.
type Asked = (
    ExportWhatOwned,
    MaxLen<String, EXPORT_FORMAT_ID_MAX>,
    MaxLen<String, EXPORT_SETTINGS_MAX>,
    FilePathOwned,
);

/// The files an export writes, with those that are there already.
async fn targets(api: &Caller, asked: &Asked) -> Result<Vec<ExportTargetOwned>, Failed> {
    let (what, format, settings, path) = asked.clone();
    let targets = api.session().exports().targets(&api.cx(), what, format, settings, path).await?;
    Ok(targets.into_inner())
}

/// Starts the job that writes `order` to `path`, where what the person `agreed` to covers every file it writes.
pub(crate) async fn start(api: Caller, order: Order, (path, agreed): (String, Agreed)) -> Result<Started, Failed> {
    let path = MaxLen::<String, PROJECT_PATH_MAX>::new(path)
        .map_err(|e| Failed::new(format!("a path is at most {PROJECT_PATH_MAX} bytes: {e}")))?;
    let asked = (order.what, format_id(order.format)?, given(order.settings)?, FilePathOwned(path));
    let files = targets(&api, &asked).await?;
    if !agreed.covers(&files) {
        return Ok(Started::Asks(files));
    }
    let files = MaxLen::new(files).map_err(|e| Failed::new(format!("too many files: {e}")))?;
    let (what, format, settings, path) = asked.clone();
    let started = api.session().exports().start(&api.cx(), what, format, settings, path, files).await;
    match started {
        Ok(job) => Ok(Started::Job(job)),
        // one came since
        Err(CallError::Api(SessionError::Exists)) => Ok(Started::Asks(targets(&api, &asked).await?)),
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

/// What a file says of the table at `path`: where it is from, its conditions and the recipe that made it. For the facts of
/// a picture of it; none where the settings leave them out.
pub fn table_facts(api: &Api, path: DataPathOwned) -> Promise<Vec<PictureFact>, Failed> {
    sw_panels::spawn(api, TASK, move |caller| async move {
        let offers = caller.session().exports().table_offers(&caller.cx(), path.clone()).await?.into_inner();
        let takes = |offer: &ExportOfferOwned| offer.kind == ExportKind::Table && offer.off.is_none();
        let offer = offers.into_iter().find(takes);
        let format = offer.ok_or_else(|| Failed::new("no format takes the table"))?.format.into_inner();
        let what = ExportWhatOwned::Table(TableExportOwned { path });
        let shown = preview(caller, Order { what, format, settings: String::new() }).await?;
        Ok(shown.facts.iter().map(fact).collect())
    })
}

/// `fact` as a picture has it, its unit behind its value.
fn fact(fact: &ExportFactOwned) -> PictureFact {
    let value = [fact.value.as_str(), fact.unit.as_str()];
    let value: Vec<&str> = value.into_iter().filter(|part| !part.is_empty()).collect();
    PictureFact { name: fact.name.as_str().to_owned(), value: value.join(" ") }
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

#[cfg(test)]
mod tests {
    use super::{Agreed, ExportTargetOwned, FilePathOwned, MaxLen};

    fn target(path: &str, exists: bool) -> ExportTargetOwned {
        ExportTargetOwned {
            path: FilePathOwned(MaxLen::new(path.to_owned()).expect("a short path")),
            exists,
        }
    }

    #[test]
    fn one_new_file_needs_no_question_and_one_that_is_there_does() {
        assert!(Agreed::Nothing.covers(&[target("a", false)]));
        assert!(!Agreed::Nothing.covers(&[target("a", true)]));
        assert!(Agreed::Path.covers(&[target("a", true)]), "the system's dialog asked");
    }

    #[test]
    fn several_files_are_named_before_the_first_is_written() {
        let new = [target("a", false), target("b", false)];
        assert!(!Agreed::Nothing.covers(&new) && !Agreed::Path.covers(&new));
        assert!(Agreed::Files(new.to_vec()).covers(&new));
    }

    #[test]
    fn what_changed_since_it_was_shown_is_asked_again() {
        let seen = Agreed::Files(vec![target("a", true), target("b", false)]);
        assert!(seen.covers(&[target("a", false), target("b", false)]), "one went");
        assert!(!seen.covers(&[target("a", true), target("b", true)]), "one came");
        assert!(!seen.covers(&[target("a", true), target("c", false)]), "another name");
    }
}
