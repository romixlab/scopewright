//! `session.exports`: the data of the caller's session written to files of other programs (FILE-15). What a table
//! holds and how a format words it is [sw_export]'s; here are the settings in force, the path and the job.

use crate::Blame;
#[cfg(not(target_arch = "wasm32"))]
use crate::EXPORTING;
use crate::host::{Export, ExportHost, ExportedSession};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use sw_api_types::{ActorKind, DataPathOwned, TrackId};
use sw_capture::Captures;
use sw_capture::eventfull_store::StoreError;
use sw_data_api::DataError;
use sw_export::api::ExportErrorOwned;
use sw_export::{Chosen, ExportError, Layers, Modules, OpenError, Origin, StartedBy, Stopping, WriteError};
use sw_exports_api::{
    EXPORT_FILES_MAX, EXPORT_FORMAT_ID_MAX, EXPORT_FORMATS_MAX, EXPORT_GROUP_ID_MAX, EXPORT_MODEL_MAX, EXPORT_MODULES_MAX,
    EXPORT_OFFERS_MAX, EXPORT_SETTINGS_MAX, EXPORT_TEXT_MAX, ExportDefaultsOwned, ExportFormatOwned, ExportModuleInfoOwned,
    ExportOfferOwned, ExportPreviewOwned, ExportRefused, ExportTargetOwned, ExportWhatOwned,
};
use sw_session::TapeError;
use sw_session_api::{ChangeKind, FilePathOwned, JobId, SessionError};
use sw_session_host::calls::connection;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;

/// What a command of the level answers.
type Reply<T> = Result<T, CallError<SessionError>>;

/// The name of an export's work, run through [Tasks::blocking](sw_session_host::Tasks::blocking).
const TASK: &str = "sw-export";

/// The settings a call gives: a JSON object by group.
type Settings = MaxLen<String, EXPORT_SETTINGS_MAX>;

/// The `exports` level of `session`, as the app `H` serves it.
pub struct ExportsLevel<'a, H> {
    process: &'a Arc<H>,
}

impl<'a, H: ExportHost> ExportsLevel<'a, H> {
    /// The level over the sessions of `process`.
    pub const fn new(process: &'a Arc<H>) -> Self {
        Self { process }
    }

    /// The actor the caller is, who a job it starts is of.
    #[cfg(not(target_arch = "wasm32"))]
    fn me(&self, cx: &CallContext) -> Reply<sw_api_types::ActorId> {
        let me = self.process.actors().me(connection(cx)).map_err(|e| Error::denied(e.to_string()))?;
        Ok(me.id)
    }

    /// The export modules in use now.
    fn in_use(&self) -> Modules {
        self.process.export_modules().modules()
    }

    /// The version of the app that files name.
    fn app_version(&self) -> String {
        self.process.app_version()
    }

    /// What `choose` makes of `settings` over those of `session`'s project and the program.
    fn how(&self, session: &H::Session, settings: &str, choose: impl Fn(&Layers<'_>) -> Result<Chosen, ExportRefused>) -> Reply<Chosen> {
        let project = self.process.exports_of(session).map_err(refused)?;
        let program = self.process.export_settings();
        let layers = Layers { program: Some(&program), project: &project, export: settings };
        let chosen = choose(&layers).map_err(refused)?;
        Ok(chosen.written_by(&self.app_version()))
    }

    /// The format commands call `id`, with `settings` over those of `session`'s project and the program.
    fn format(&self, session: &H::Session, (id, settings): (&str, &str)) -> Reply<Chosen> {
        self.how(session, settings, |layers| self.in_use().choose(id, layers))
    }

    /// Refuses the export of the caller of `cx` by the command `path` to `format`, called `id`, over the instruction files
    /// `instructions`, that the gate judged as another one than it is now.
    fn let_run(&self, cx: &CallContext, (path, id): (&str, &str), format: &Reply<Chosen>, instructions: &[String]) -> Reply<()> {
        let sends = format.as_ref().is_ok_and(Chosen::has_network);
        let export = Export { path, format: id, sends, instructions };
        Ok(self.process.let_run(cx, &export)?)
    }

    /// The format `chosen` for the command `path`, which writes no file, once the caller of `cx` may run it and may have what
    /// `what` exports of `session`.
    fn let_out(
        &self,
        (cx, session): (&CallContext, &H::Session),
        path: &str,
        chosen: (&str, &str),
        what: &ExportWhatOwned,
    ) -> Reply<Chosen> {
        let format = self.format(session, chosen);
        self.let_run(cx, (path, chosen.0), &format, &[])?;
        let format = format?;
        self.process.let_read(cx, session, what.tracks())?;
        Ok(format)
    }

    /// Who the caller of `cx` starts a program as. One that is not known is no person.
    fn started_by(&self, cx: &CallContext) -> StartedBy {
        let me = self.process.actors().me(connection(cx));
        if me.is_ok_and(|me| me.kind == ActorKind::Person) {
            StartedBy::Person
        } else {
            StartedBy::Other
        }
    }
}

impl<H: ExportHost> sw_exports_api::Exports for ExportsLevel<'_, H> {
    async fn formats(&self, _cx: &CallContext) -> Reply<MaxLen<Vec<ExportFormatOwned>, EXPORT_FORMATS_MAX>> {
        Ok(self.in_use().formats())
    }

    async fn modules(&self, cx: &CallContext) -> Reply<MaxLen<Vec<ExportModuleInfoOwned>, EXPORT_MODULES_MAX>> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let modules = Arc::clone(self.process.export_modules());
            // looked for again, as a program may have come or changed since; while another look runs its last answer holds
            if sw_session_host::host::blocking(&**self.process.tasks(), TASK, move || modules.look()).await? {
                self.process.note(ChangeKind::Sessions);
            }
        }
        Ok(match self.started_by(cx) {
            StartedBy::Person => self.in_use().list(),
            StartedBy::Other => self.in_use().list_for_others(),
        })
    }

    async fn group_model(&self, _cx: &CallContext, group: MaxLen<String, EXPORT_GROUP_ID_MAX>) -> Reply<MaxLen<Vec<u8>, EXPORT_MODEL_MAX>> {
        self.in_use().group_model(&group).map_err(refused)
    }

    async fn offers(&self, cx: &CallContext, track: TrackId) -> Reply<MaxLen<Vec<ExportOfferOwned>, EXPORT_OFFERS_MAX>> {
        let captures = self.process.session_of(cx)?.tapes().captures().clone();
        Ok(sw_export::offers(&self.in_use(), &captures, track))
    }

    async fn table_offers(&self, cx: &CallContext, path: DataPathOwned) -> Reply<MaxLen<Vec<ExportOfferOwned>, EXPORT_OFFERS_MAX>> {
        let session = self.process.session_of(cx)?;
        let (modules, captures) = (self.in_use(), session.tapes().captures().clone());
        // what is said of a table lies in the project's file
        let work = move || sw_export::table_offers(&modules, &captures, &path).map_err(not_opened);
        sw_session_host::host::blocking(&**session.tasks(), TASK, work).await?
    }

    async fn defaults(&self, cx: &CallContext) -> Reply<ExportDefaultsOwned> {
        let session = self.process.session_of(cx)?;
        let project = self.process.exports_of(&session).map_err(refused)?;
        let program = self.process.export_settings();
        sw_export::defaults(&self.in_use(), &program, project).map_err(refused)
    }

    async fn set_project_settings(&self, cx: &CallContext, settings: Settings) -> Reply<()> {
        let settings = sw_export::checked(&self.in_use(), settings).map_err(refused)?;
        self.process.keep_exports(cx, &settings).await.map_err(not_kept)?;
        // the project has something new to save
        self.process.note(ChangeKind::Sessions);
        Ok(())
    }

    async fn preview(
        &self,
        cx: &CallContext,
        what: ExportWhatOwned,
        format: MaxLen<String, EXPORT_FORMAT_ID_MAX>,
        settings: Settings,
    ) -> Reply<ExportPreviewOwned> {
        let session = self.process.session_of(cx)?;
        let mut format = self.let_out((cx, &session), "session.exports.preview", (&format, &settings), &what)?;
        let origin = origin(&*session, &what, self.app_version())?;
        let describers = Arc::clone(session.describers());
        let (waits, by, held) = (Waits::new(), self.started_by(cx), Arc::clone(&session));
        let stopping = waits.stopping();
        let work = move || {
            let captures = captures_for(&*held, &format).map_err(not_opened)?;
            sw_export::check(&captures, &what).map_err(not_opened)?;
            let blame = started(&mut format, by, stopping)?;
            let asked = sw_export::Asked {
                captures: &captures,
                what: &what,
                origin: &origin,
                describers: &describers,
            };
            sw_export::preview(asked, &format).map_err(|error| not_written(&blame, error))
        };
        let shown = sw_session_host::host::blocking(&**session.tasks(), TASK, work).await;
        drop(waits);
        shown?
    }

    async fn text(&self, cx: &CallContext, what: ExportWhatOwned, settings: Settings) -> Reply<MaxLen<String, EXPORT_TEXT_MAX>> {
        let session = self.process.session_of(cx)?;
        let format = self.how(&session, &settings, |layers| sw_export::text_format(&self.in_use(), layers))?;
        self.process.let_read(cx, &session, what.tracks())?;
        let captures = session.tapes().captures().clone();
        let origin = origin(&*session, &what, self.app_version())?;
        let describers = Arc::clone(session.describers());
        let work = move || {
            let opened = sw_export::open(&captures, &what, &origin, &describers).map_err(not_opened)?;
            sw_export::text(opened, &format).map_err(|error| not_written(&Blame::of(&format), error))
        };
        sw_session_host::host::blocking(&**session.tasks(), TASK, work).await?
    }

    #[cfg_attr(target_arch = "wasm32", expect(unused_variables, reason = "the browser writes no files by path"))]
    async fn targets(
        &self,
        cx: &CallContext,
        what: ExportWhatOwned,
        format: MaxLen<String, EXPORT_FORMAT_ID_MAX>,
        settings: Settings,
        path: FilePathOwned,
    ) -> Reply<MaxLen<Vec<ExportTargetOwned>, EXPORT_FILES_MAX>> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let session = self.process.session_of(cx)?;
            let mut format = self.let_out((cx, &session), "session.exports.targets", (&format, &settings), &what)?;
            let path = job::file(&**self.process, cx, job::PATH, (&path.0, format.extension()))?;
            let origin = origin(&*session, &what, self.app_version())?;
            let describers = Arc::clone(session.describers());
            let (waits, by, held) = (Waits::new(), self.started_by(cx), Arc::clone(&session));
            let stopping = waits.stopping();
            let work = move || {
                let captures = captures_for(&*held, &format);
                let opened = captures.and_then(|captures| sw_export::open(&captures, &what, &origin, &describers));
                let opened = opened.map_err(not_opened)?;
                let blame = started(&mut format, by, stopping)?;
                let ready = sw_export::ready(opened, format, &path).map_err(|error| not_written(&blame, error))?;
                job::listed(ready.targets())
            };
            let listed = sw_session_host::host::blocking(&**session.tasks(), TASK, work).await;
            drop(waits);
            listed?
        }
        #[cfg(target_arch = "wasm32")]
        return Err(H::no_files().into());
    }

    #[cfg_attr(target_arch = "wasm32", expect(unused_variables, reason = "the browser writes no files by path"))]
    async fn start(
        &self,
        cx: &CallContext,
        what: ExportWhatOwned,
        format: MaxLen<String, EXPORT_FORMAT_ID_MAX>,
        settings: Settings,
        path: FilePathOwned,
        files: MaxLen<Vec<ExportTargetOwned>, EXPORT_FILES_MAX>,
    ) -> Reply<JobId> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let session = self.process.session_of(cx)?;
            let chosen = self.format(&session, (&format, &settings));
            let named: Vec<&str> = files.iter().map(|target| target.path.0.as_str()).collect();
            let resolved = chosen.as_ref().ok().map(|format| job::files(&**self.process, cx, (&path.0, &named), format));
            let instructions = resolved.as_ref().and_then(|to| to.as_ref().ok()).map(|to| to.instructions.as_slice());
            let is_let = self.let_run(cx, (EXPORTING, &format), &chosen, instructions.unwrap_or_default());
            let format = chosen?;
            sw_export::check(session.tapes().captures(), &what).map_err(not_opened)?;
            self.process.let_read(cx, &session, what.tracks())?;
            let to = resolved.expect("resolved for a format that is there")?;
            is_let?;
            let path = to.path;
            let agreed = job::Agreed::new(to.others.into_iter().zip(files.iter().map(|target| target.exists)).collect());
            agreed.free(&path)?;
            let origin = origin(&*session, &what, self.app_version())?;
            let by = self.started_by(cx);
            job::start::<H>(&session, self.me(cx)?, job::Plan { what, format, by, path, agreed, origin })
        }
        #[cfg(target_arch = "wasm32")]
        return Err(H::no_files().into());
    }
}

/// The files that the call `start` of the caller of `cx` with the JSON text `args` writes and that agents follow as
/// instructions; none for a person, nor for a call that `start` refuses.
#[cfg(not(target_arch = "wasm32"))]
pub fn instructions<H: ExportHost>(process: &Arc<H>, cx: &CallContext, args: &str) -> Vec<String> {
    let Ok(args) = serde_json::from_str::<serde_json::Value>(args) else {
        return Vec::new();
    };
    let text = |name: &str| args.get(name).and_then(serde_json::Value::as_str);
    let (Some(id), Some(settings), Some(path)) = (text("format"), text("settings"), text("path")) else {
        return Vec::new();
    };
    let files = args.get("files").and_then(serde_json::Value::as_array).into_iter().flatten();
    let files: Vec<&str> = files.filter_map(|target| target.get("path")?.as_str()).collect();
    let level = ExportsLevel::new(process);
    let Ok(session) = process.session_of(cx) else {
        return Vec::new();
    };
    let Ok(format) = level.format(&session, (id, settings)) else {
        return Vec::new();
    };
    job::files(&**process, cx, (path, &files), &format).map_or_else(|_refused| Vec::new(), |to| to.instructions)
}

/// The browser writes no files by path.
#[cfg(target_arch = "wasm32")]
pub fn instructions<H: ExportHost>(_process: &Arc<H>, _cx: &CallContext, _args: &str) -> Vec<String> {
    Vec::new()
}

/// Where `what` of `session` comes from, as its file by version `app` of the app says.
fn origin(session: &impl ExportedSession, what: &ExportWhatOwned, app: String) -> Result<Origin, CallError<SessionError>> {
    let project = session.info().name.to_string();
    Origin::of(what, &session.tapes(), (project, app)).map_err(|error| Error::internal(error.to_string()).into())
}

/// The answer to settings that the project did not keep.
fn not_kept(error: CallError<DataError>) -> CallError<SessionError> {
    match error {
        CallError::Api(DataError::Setting { .. }) => refused(ExportRefused::Settings),
        CallError::Api(error @ DataError::Path { .. }) => sw_session_host::calls::wrong_state(&error.to_string()),
        CallError::Api(error) => Error::internal(error.to_string()).into(),
        other => other.map_api(|_refused| SessionError::Export { why: ExportRefused::Settings }),
    }
}

/// The refusal of an export, for `why`.
fn refused(why: ExportRefused) -> CallError<SessionError> {
    CallError::Api(SessionError::Export { why })
}

/// The answer to an export whose data does not open.
fn not_opened(error: OpenError) -> CallError<SessionError> {
    match error {
        OpenError::Refused(why) => refused(why),
        OpenError::NotSeries => CallError::Api(SessionError::NotSeries),
        OpenError::Scales => refused(ExportRefused::Unfit),
        OpenError::Dataset(_) => refused(ExportRefused::TableUnread),
        other => Error::internal(other.to_string()).into(),
    }
}

/// What an export in `format` reads of `session`. A format of blocks gets only what the files hold, so what the session's
/// writers hold of runs that go on is sealed and placed first. It waits for the disk: not for a caller's own task.
fn captures_for(session: &impl ExportedSession, format: &Chosen) -> Result<Captures, OpenError> {
    if !format.takes_blocks() {
        return Ok(session.tapes().captures().clone());
    }
    let mut tapes = session.tapes();
    tapes.seal_runs().and_then(|()| tapes.seal_recording()).map_err(|error| match error {
        TapeError::Capture(error) => OpenError::Lane(error),
        error => OpenError::Store(StoreError::Read(Box::new(error))),
    })?;
    let captures = tapes.captures().clone();
    drop(tapes);
    captures.store().project().flush().map_err(OpenError::Store)?;
    Ok(captures)
}

/// A call that waits for its answer. Dropped with the call, it stops the program that was started for it.
struct Waits(Arc<AtomicBool>);

impl Waits {
    fn new() -> Self {
        Self(Arc::new(AtomicBool::new(false)))
    }

    /// Whether the call is gone, for the start of its program.
    fn stopping(&self) -> Stopping {
        let is_gone = Arc::clone(&self.0);
        Arc::new(move || is_gone.load(Ordering::Acquire))
    }
}

impl Drop for Waits {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

/// Starts the program of `format`, where it has one, for `by`, unless `stopping` says that the call is gone.
fn started(format: &mut Chosen, by: StartedBy, stopping: Stopping) -> Reply<Blame> {
    let begun = format.start(by, stopping);
    let blame = Blame::of(format);
    begun.map_err(|error| Error::internal(blame.not_started(&error)))?;
    Ok(blame)
}

/// The answer to an export whose rows were not worded; a failure of its program names it, as `blame` words it.
fn not_written(blame: &Blame, error: WriteError) -> CallError<SessionError> {
    match error {
        WriteError::Open(error) => not_opened(error),
        WriteError::Export(ExportError::Module(ExportErrorOwned::Unfit { .. } | ExportErrorOwned::Setting { .. })) => {
            refused(ExportRefused::Unfit)
        }
        WriteError::Export(error) => Error::internal(blame.words(&error).unwrap_or_else(|| error.to_string())).into(),
    }
}

/// The export to a file, as a job of the session.
#[cfg(not(target_arch = "wasm32"))]
mod job {
    use super::{Reply, TASK, captures_for};
    use crate::host::{ExportHost, ExportedSession};
    use crate::{Blame, EXPORTING, closed};
    use core::cell::Cell;
    use core::ops::ControlFlow;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use sw_api_types::{ActorId, ActorKind, LimitError};
    use sw_capture::Captures;
    use sw_export::{Chosen, ExportError, Origin, Progress, StartFailed, StartedBy, WriteError, is_there};
    use sw_exports_api::{EXPORT_FILES_MAX, ExportTargetOwned, ExportWhatOwned};
    use sw_jobs::{Ended, Stop};
    use sw_session_api::{ChangeKind, FilePathOwned, JOBS_MAX, JobId, SessionError};
    use sw_session_host::calls::{connection, invalid};
    use wire_weaver::CallContext;
    use wire_weaver::call::{CallError, Error};
    use ww_api::prelude::MaxLen;
    use ww_si::Permille;

    /// The job's phase while the data is read and computed.
    const COMPUTING: &str = "computing";
    /// The job's phase while the format's program starts.
    const STARTING: &str = "starting";
    /// The job's phase while the file is written.
    const WRITING: &str = "writing";
    /// The job's phase while the format works on after the last row.
    const FINISHING: &str = "finishing";
    /// The argument `path` of the commands.
    pub(super) const PATH: u8 = 3;
    /// The argument `files` of the command.
    pub(super) const FILES: u8 = 4;

    /// An export to write.
    pub(super) struct Plan {
        pub(super) what: ExportWhatOwned,
        pub(super) format: Chosen,
        /// Who the program of the format is started for.
        pub(super) by: StartedBy,
        /// The file, resolved for the caller.
        pub(super) path: PathBuf,
        pub(super) agreed: Agreed,
        pub(super) origin: Origin,
    }

    /// The files the caller of an export agreed to, resolved for them.
    pub(super) struct Agreed {
        all: Vec<PathBuf>,
        /// Those of them that may be written over.
        replace: Vec<PathBuf>,
    }

    impl Agreed {
        /// Of `files`, each with whether it may be written over.
        pub(super) fn new(files: Vec<(PathBuf, bool)>) -> Self {
            let replace = files.iter().filter(|(_, may_replace)| *may_replace).map(|(file, _)| file.clone()).collect();
            Self { all: files.into_iter().map(|(file, _)| file).collect(), replace }
        }

        /// Refuses `path` where a file is there already that may not be written over. The files beside it are known once the
        /// format named them.
        pub(super) fn free(&self, path: &Path) -> Reply<()> {
            if is_there(path) && !self.replace.iter().any(|named| named == path) {
                return Err(CallError::Api(SessionError::Exists));
            }
            Ok(())
        }

        /// The first of `targets` that is neither `path`, which the caller named, nor one of these.
        fn other<'t>(&self, path: &Path, targets: &'t [PathBuf]) -> Option<&'t PathBuf> {
            targets.iter().find(|target| *target != path && !self.all.contains(target))
        }
    }

    /// Why an export left no file.
    enum Failed {
        Write(WriteError),
        /// The format's program was not started, ended early or refused: which and why.
        Program(String),
        /// The export was stopped.
        Stopped,
        /// One of the files must not be written over: why.
        Never(&'static str),
        /// The format has a file that the caller did not agree to.
        Other(PathBuf),
    }

    /// The file `path`, given as `argument`, names for the caller of `cx` to write, a relative one in the projects folder,
    /// with `extension` where it has none. Only a person's lies among the export programs.
    pub(super) fn file<H: ExportHost>(process: &H, cx: &CallContext, argument: u8, (path, extension): (&str, &str)) -> Reply<PathBuf> {
        let folders = process.folders().ok_or_else(H::no_files)?;
        let me = process.actors().me(connection(cx)).map_err(|e| Error::denied(e.to_string()))?;
        let listed = (argument == FILES && me.kind != ActorKind::Person).then(|| in_projects(&folders, path)).flatten();
        let named = (listed.unwrap_or(path), extension, argument);
        // A person's path comes back as given; a relative one never means the folder the app was started in.
        let file = folders.projects().join(process.file_to_write(&folders, cx, named)?);
        if me.kind != ActorKind::Person && closed(&folders, &file) {
            return Err(CallError::Api(SessionError::PathRefused));
        }
        never::<H>(&file).map_or(Ok(file), |why| Err(invalid(argument, why)))
    }

    /// The files an export names, resolved for its caller.
    pub(super) struct Files {
        pub(super) path: PathBuf,
        pub(super) others: Vec<PathBuf>,
        /// Those of them that agents follow as instructions, for a caller who is no person.
        pub(super) instructions: Vec<String>,
    }

    /// The file `path` and the files `others` that an export in `format` names for the caller of `cx`. The others may have the
    /// extension of any file the format writes.
    pub(super) fn files<H: ExportHost>(process: &H, cx: &CallContext, (path, others): (&str, &[&str]), format: &Chosen) -> Reply<Files> {
        let mut instructions = Vec::new();
        let is_person = process.actors().me(connection(cx)).is_ok_and(|me| me.kind == ActorKind::Person);
        let mut resolved = |argument: u8, named: &str| -> Reply<PathBuf> {
            let extension = if argument == FILES {
                format.extension_of(Path::new(named))
            } else {
                format.extension()
            };
            let file = file(process, cx, argument, (named, extension))?;
            // a link of such a name counts too: an agent reads what it leads to
            let mut link = Path::new(named).to_owned();
            if link.extension().is_none() {
                link.set_extension(extension);
            }
            let follows = sw_agent::is_instructions(&link) || sw_agent::is_instructions(&file);
            let shown = file.display().to_string();
            if follows && !is_person && !instructions.contains(&shown) {
                instructions.push(shown);
            }
            Ok(file)
        };
        let path = resolved(PATH, path)?;
        let others = others.iter().map(|other| resolved(FILES, other)).collect::<Reply<_>>()?;
        Ok(Files { path, others, instructions })
    }

    /// `path` within the projects folder, for a whole path into it: `targets` lists whole paths, and an agent that writes in
    /// that folder alone gives them back.
    fn in_projects<'p>(folders: &sw_paths::Folders, path: &'p str) -> Option<&'p str> {
        let projects = folders.projects().canonicalize().ok()?;
        Path::new(path).strip_prefix(projects).ok()?.to_str()
    }

    /// Why `file` is never written, whatever the caller says; `None`: it can be.
    fn never<H: ExportHost>(file: &Path) -> Option<&'static str> {
        if file.extension().is_some_and(|found| found.eq_ignore_ascii_case(H::PROJECT_EXTENSION)) {
            return Some("a project's file is not exported over");
        }
        file.is_dir().then_some("a folder is there")
    }

    /// The name of `file` alone: it lies beside the one asked for, and a long path would be cut.
    fn named(file: &Path) -> String {
        file.file_name().map_or_else(String::new, |name| name.to_string_lossy().into_owned())
    }

    /// `targets` as the command answers them, each with whether a file is there.
    pub(super) fn listed(targets: &[PathBuf]) -> Reply<MaxLen<Vec<ExportTargetOwned>, EXPORT_FILES_MAX>> {
        let target = |path: &PathBuf| {
            let text = MaxLen::new(path.display().to_string()).map_err(|_long| invalid(PATH, "the name of a file is too long"))?;
            Ok(ExportTargetOwned { path: FilePathOwned(text), exists: is_there(path) })
        };
        let listed = targets.iter().map(target).collect::<Reply<Vec<_>>>()?;
        MaxLen::new(listed).map_err(|_many| Error::internal("a format names more files than the contract allows").into())
    }

    /// Starts the job that writes `plan` for `actor`.
    pub(super) fn start<H: ExportHost>(session: &Arc<H::Session>, actor: ActorId, plan: Plan) -> Reply<JobId> {
        let Ok((job, stop)) = session.jobs().start(EXPORTING, actor, COMPUTING) else {
            let max = u32::try_from(JOBS_MAX).expect("JOBS_MAX fits a u32");
            return Err(CallError::Api(SessionError::Limit { limit: LimitError::TooMany { max } }));
        };
        let task = Arc::clone(session);
        let work = Box::new(move || {
            let captures = captures_for(&*task, &plan.format).map_err(|error| Failed::Write(WriteError::Open(error)));
            let written = captures.and_then(|captures| write::<H>(&task, &captures, plan, (job, &stop)));
            end::<H>(&task, job, written);
        });
        if let Err(error) = session.tasks().blocking(TASK, work) {
            session.jobs().end(job, Ended::Failed("no task started"));
            session.note(ChangeKind::Jobs);
            return Err(H::not_begun(&error));
        }
        session.note(ChangeKind::Jobs);
        Ok(job)
    }

    /// Writes `plan` from `captures`, telling job `job` how far it got, until it is done or `stop` is asked.
    fn write<H: ExportHost>(session: &H::Session, captures: &Captures, plan: Plan, (job, stop): (JobId, &Stop)) -> Result<(), Failed> {
        let Plan { what, mut format, by, path, agreed, origin } = plan;
        let tell = |done: u16, phase: &str| {
            session.jobs().progress(job, Permille::new(done), phase);
            session.note(ChangeKind::Jobs);
        };
        let opened =
            sw_export::open(captures, &what, &origin, session.describers()).map_err(|error| Failed::Write(WriteError::Open(error)))?;
        let blame = started((&mut format, by), stop, &tell)?;
        let ready = sw_export::ready(opened, format, &path).map_err(|error| failed(&blame, error))?;
        if let Some(why) = ready.targets().iter().find_map(|file| never::<H>(file)) {
            return Err(Failed::Never(why));
        }
        if let Some(other) = agreed.other(&path, ready.targets()) {
            return Err(Failed::Other(other.clone()));
        }
        let told = Cell::new((0, WRITING));
        let pace = |progress: Progress| {
            if stop.asked() {
                return ControlFlow::Break(());
            }
            let now = progress
                .end_permille
                .map_or_else(|| (permille(progress), WRITING), |done| (done.min(1000), FINISHING));
            if told.replace(now) != now {
                tell(now.0, now.1);
            }
            ControlFlow::Continue(())
        };
        ready.write(&agreed.replace, &pace).map_err(|error| failed(&blame, error))
    }

    /// Starts the program of `format`, where it has one, for `by`, unless `stop` is asked first; `tell` hears the phase.
    fn started((format, by): (&mut Chosen, StartedBy), stop: &Stop, tell: &dyn Fn(u16, &str)) -> Result<Blame, Failed> {
        if format.program().is_none() {
            return Ok(Blame::of(format));
        }
        tell(0, STARTING);
        let stop = stop.clone();
        let begun = format.start(by, Arc::new(move || stop.asked()));
        let blame = Blame::of(format);
        begun.map_err(|error| match error {
            StartFailed::Stopped => Failed::Stopped,
            StartFailed::Failed(_) => Failed::Program(blame.not_started(&error)),
        })?;
        tell(0, WRITING);
        Ok(blame)
    }

    /// Why no file is left for `error`, with the name of the program that `blame` says it is of.
    fn failed(blame: &Blame, error: WriteError) -> Failed {
        match error {
            WriteError::Export(ExportError::Stopped) => Failed::Stopped,
            WriteError::Export(error) => match blame.words(&error) {
                Some(why) => Failed::Program(why),
                None => Failed::Write(WriteError::Export(error)),
            },
            WriteError::Open(_) => Failed::Write(error),
        }
    }

    /// How much of the rows `progress` wrote, in thousandths; none while their number is not known.
    fn permille(progress: Progress) -> u16 {
        let Some(total) = progress.total.filter(|total| *total > 0) else {
            return 0;
        };
        let done = u128::from(progress.rows.min(total)) * 1000 / u128::from(total);
        u16::try_from(done).unwrap_or(1000)
    }

    /// Ends `job` as `written` says; a failure is logged too.
    fn end<H: ExportHost>(session: &H::Session, job: JobId, written: Result<(), Failed>) {
        let why = match written {
            Ok(()) => None,
            Err(Failed::Stopped) => {
                session.jobs().end(job, Ended::Cancelled);
                session.note(ChangeKind::Jobs);
                return;
            }
            Err(Failed::Write(error)) => Some(error.to_string()),
            Err(Failed::Program(why)) => Some(why),
            Err(Failed::Never(why)) => Some(why.to_owned()),
            Err(Failed::Other(file)) => Some(format!("it would also write {}, which was not agreed to", named(&file))),
        };
        if let Some(why) = &why {
            H::log_failed(why);
        }
        session.jobs().end(job, why.as_deref().map_or(Ended::Done, Ended::Failed));
        session.note(ChangeKind::Jobs);
    }
}
