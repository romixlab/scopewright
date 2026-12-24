//! `session.exports`: the data of the caller's session written to files of other programs (FILE-15). What a table
//! holds and how a format words it is [sw_export]'s; here are the settings in force, the path and the job.

use super::{Reply, SessionArea};
use crate::calls::tape_error;
use crate::export_modules::Blame;
use crate::lock::locked;
use crate::process::Process;
use crate::state::Session;
use std::sync::Arc;
use sw_api_types::TrackId;
use sw_export::api::ExportErrorOwned;
use sw_export::{Chosen, ExportError, Layers, Modules, OpenError, Origin, WriteError};
use sw_session_api::{
    ChangeKind, EXPORT_FILES_MAX, EXPORT_FORMAT_ID_MAX, EXPORT_FORMATS_MAX, EXPORT_GROUP_ID_MAX, EXPORT_MODEL_MAX, EXPORT_MODULES_MAX,
    EXPORT_OFFERS_MAX, EXPORT_SETTINGS_MAX, EXPORT_TEXT_MAX, ExportDefaultsOwned, ExportFormatOwned, ExportModuleInfoOwned,
    ExportOfferOwned, ExportPreviewOwned, ExportRefused, ExportTargetOwned, ExportWhatOwned, FilePathOwned, JobId, SessionError,
};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;

/// The name of an export's work, run through [Tasks::blocking](crate::Tasks::blocking).
const TASK: &str = "sw-export";

/// The settings a call gives: a JSON object by group.
type Settings = MaxLen<String, EXPORT_SETTINGS_MAX>;

/// The `exports` level of `session`, as [Commands](crate::Commands) serves it.
pub struct ExportsLevel<'a> {
    /// The area it is a level of, whose helpers it shares.
    area: SessionArea<'a>,
}

impl<'a> ExportsLevel<'a> {
    pub(super) fn new(process: &'a Arc<Process>) -> Self {
        Self { area: SessionArea::new(process) }
    }

    /// The export modules in use now.
    fn in_use(&self) -> Modules {
        self.area.process.export_modules.modules()
    }

    /// What `choose` makes of `settings` over those of `session`'s project and the program.
    fn how(&self, session: &Session, settings: &str, choose: impl Fn(&Layers<'_>) -> Result<Chosen, ExportRefused>) -> Reply<Chosen> {
        let project = session.tapes().export_settings();
        let program = locked(&self.area.process.exports).clone();
        let layers = Layers { program: Some(&program), project: &project, export: settings };
        choose(&layers).map_err(refused)
    }

    /// The format commands call `id`, with `settings` over those of `session`'s project and the program.
    fn format(&self, session: &Session, id: &str, settings: &str) -> Reply<Chosen> {
        self.how(session, settings, |layers| self.in_use().choose(id, layers))
    }
}

impl sw_session_api::exports::Exports for ExportsLevel<'_> {
    async fn formats(&self, _cx: &CallContext) -> Reply<MaxLen<Vec<ExportFormatOwned>, EXPORT_FORMATS_MAX>> {
        Ok(self.in_use().formats())
    }

    async fn modules(&self, _cx: &CallContext) -> Reply<MaxLen<Vec<ExportModuleInfoOwned>, EXPORT_MODULES_MAX>> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let modules = Arc::clone(&self.area.process.export_modules);
            // read again, as a program may have come or changed since; while another look runs its last answer holds
            if crate::host::blocking(&*self.area.process.tasks, TASK, move || modules.look()).await? {
                self.area.process.note(ChangeKind::Sessions);
            }
        }
        Ok(self.in_use().list())
    }

    async fn group_model(&self, _cx: &CallContext, group: MaxLen<String, EXPORT_GROUP_ID_MAX>) -> Reply<MaxLen<Vec<u8>, EXPORT_MODEL_MAX>> {
        self.in_use().group_model(&group).map_err(refused)
    }

    async fn offers(&self, cx: &CallContext, track: TrackId) -> Reply<MaxLen<Vec<ExportOfferOwned>, EXPORT_OFFERS_MAX>> {
        let captures = self.area.session(cx).tapes().captures().clone();
        Ok(sw_export::offers(&self.in_use(), &captures, track))
    }

    async fn defaults(&self, cx: &CallContext) -> Reply<ExportDefaultsOwned> {
        let project = self.area.session(cx).tapes().export_settings();
        let program = locked(&self.area.process.exports).clone();
        sw_export::defaults(&self.in_use(), &program, project).map_err(refused)
    }

    async fn set_project_settings(&self, cx: &CallContext, settings: Settings) -> Reply<()> {
        let session = self.area.session(cx);
        let settings = sw_export::checked(&self.in_use(), settings).map_err(refused)?;
        session.change_tapes(|tapes| tapes.set_export_settings(settings)).map_err(tape_error)?;
        // the project has something new to save
        self.area.process.note(ChangeKind::Sessions);
        Ok(())
    }

    async fn preview(
        &self,
        cx: &CallContext,
        what: ExportWhatOwned,
        format: MaxLen<String, EXPORT_FORMAT_ID_MAX>,
        settings: Settings,
    ) -> Reply<ExportPreviewOwned> {
        let session = self.area.session(cx);
        let mut format = self.format(&session, &format, &settings)?;
        let captures = session.tapes().captures().clone();
        let origin = origin(&session, &what);
        let describers = Arc::clone(&session.describers);
        let work = move || {
            let opened = sw_export::open(&captures, &what, &origin, &describers).map_err(not_opened)?;
            let blame = started(&mut format)?;
            sw_export::preview(opened, &format).map_err(|error| not_written(&blame, error))
        };
        crate::host::blocking(&*session.tasks, TASK, work).await?
    }

    async fn text(&self, cx: &CallContext, what: ExportWhatOwned, settings: Settings) -> Reply<MaxLen<String, EXPORT_TEXT_MAX>> {
        let session = self.area.session(cx);
        let format = self.how(&session, &settings, |layers| sw_export::text_format(&self.in_use(), layers))?;
        let captures = session.tapes().captures().clone();
        let origin = origin(&session, &what);
        let describers = Arc::clone(&session.describers);
        let work = move || {
            let opened = sw_export::open(&captures, &what, &origin, &describers).map_err(not_opened)?;
            sw_export::text(opened, &format).map_err(|error| not_written(&Blame::of(&format), error))
        };
        crate::host::blocking(&*session.tasks, TASK, work).await?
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
            let session = self.area.session(cx);
            let mut format = self.format(&session, &format, &settings)?;
            let path = job::file(self.area.process, cx, (&path.0, format.extension()))?;
            let captures = session.tapes().captures().clone();
            let origin = origin(&session, &what);
            let describers = Arc::clone(&session.describers);
            let work = move || {
                let opened = sw_export::open(&captures, &what, &origin, &describers).map_err(not_opened)?;
                let blame = started(&mut format)?;
                let ready = sw_export::ready(opened, format, &path).map_err(|error| not_written(&blame, error))?;
                job::listed(ready.targets())
            };
            crate::host::blocking(&*session.tasks, TASK, work).await?
        }
        #[cfg(target_arch = "wasm32")]
        return Err(Error::unavailable(crate::project::NO_FILES).into());
    }

    #[cfg_attr(target_arch = "wasm32", expect(unused_variables, reason = "the browser writes no files by path"))]
    async fn start(
        &self,
        cx: &CallContext,
        what: ExportWhatOwned,
        format: MaxLen<String, EXPORT_FORMAT_ID_MAX>,
        settings: Settings,
        path: FilePathOwned,
        replace: bool,
    ) -> Reply<JobId> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let session = self.area.session(cx);
            let format = self.format(&session, &format, &settings)?;
            sw_export::check(session.tapes().captures(), &what).map_err(not_opened)?;
            let path = job::file(self.area.process, cx, (&path.0, format.extension()))?;
            job::free(&path, replace)?;
            let origin = origin(&session, &what);
            job::start(&session, self.area.me(cx)?, job::Plan { what, format, path, replace, origin })
        }
        #[cfg(target_arch = "wasm32")]
        return Err(Error::unavailable(crate::project::NO_FILES).into());
    }
}

/// Where `what` of `session` comes from, as its file says.
fn origin(session: &Session, what: &ExportWhatOwned) -> Origin {
    let project = session.info().name.to_string();
    let tapes = session.tapes();
    // Each file once: several tracks are often of one.
    let mut files: Vec<String> = Vec::new();
    for track in what.tracks() {
        let file = tapes.run(track.run).and_then(|(_, run)| run.file().map(str::to_owned));
        files.extend(file.filter(|file| !files.contains(file)));
    }
    let file = (!files.is_empty()).then(|| files.join(", "));
    Origin { project, file, app: env!("CARGO_PKG_VERSION").to_owned() }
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
        other => Error::internal(other.to_string()).into(),
    }
}

/// Starts the program of `format`, where it has one, for a call that is not stopped before its answer.
fn started(format: &mut Chosen) -> Reply<Blame> {
    let begun = format.start(Arc::new(|| false));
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
    use super::{Reply, TASK};
    use crate::calls::{connection, invalid};
    use crate::export_modules::{Blame, closed};
    use crate::lock::locked;
    use crate::process::Process;
    use crate::project;
    use crate::state::Session;
    use core::cell::Cell;
    use core::ops::ControlFlow;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use sw_api_types::{ActorId, ActorKind, LimitError};
    use sw_capture::Captures;
    use sw_export::{Chosen, ExportError, Origin, Progress, StartFailed, WriteError};
    use sw_jobs::{Ended, Stop};
    use sw_session_api::{ChangeKind, EXPORT_FILES_MAX, ExportTargetOwned, ExportWhatOwned, FilePathOwned, JOBS_MAX, JobId, SessionError};
    use wire_weaver::CallContext;
    use wire_weaver::call::{CallError, Error};
    use ww_api::prelude::MaxLen;
    use ww_si::Permille;

    /// The command, as the job names it.
    const COMMAND: &str = "session.exports.start";
    /// The job's phase while the data is read and computed.
    const COMPUTING: &str = "computing";
    /// The job's phase while the format's program starts.
    const STARTING: &str = "starting";
    /// The job's phase while the file is written.
    const WRITING: &str = "writing";
    /// The job's phase while the format works on after the last row.
    const FINISHING: &str = "finishing";
    /// The argument `path` of the command.
    const PATH: u8 = 3;

    /// An export to write.
    pub(super) struct Plan {
        pub(super) what: ExportWhatOwned,
        pub(super) format: Chosen,
        /// The file, resolved for the caller.
        pub(super) path: PathBuf,
        /// Whether the files there are written over.
        pub(super) replace: bool,
        pub(super) origin: Origin,
    }

    /// Why an export left no file.
    enum Failed {
        Write(WriteError),
        /// The format's program was not started, ended early or refused: which and why.
        Program(String),
        /// The export was stopped.
        Stopped,
        /// A file is at the path, or beside it where the format writes another.
        Exists,
        /// One of the files must not be written over: why.
        Never(&'static str),
    }

    /// The file `path` names for the caller of `cx` to write, a relative one in the projects folder, with `extension`
    /// where it has none. Only a person's lies among the export programs.
    pub(super) fn file(process: &Process, cx: &CallContext, (path, extension): (&str, &str)) -> Reply<PathBuf> {
        let folders = locked(&process.folders).clone().ok_or_else(|| Error::unavailable(project::NO_FILES))?;
        let by = (cx, sw_actors::Access::Write);
        // A person's path comes back as given; a relative one never means the folder the app was started in.
        let file = folders.projects().join(project::file_named(&folders, &process.actors, by, (path, extension))?);
        let me = process.actors.me(connection(cx)).map_err(|e| Error::denied(e.to_string()))?;
        if me.kind != ActorKind::Person && closed(&folders, &file) {
            return Err(CallError::Api(SessionError::PathRefused));
        }
        never(&file).map_or(Ok(file), |why| Err(invalid(PATH, why)))
    }

    /// Why `file` is never written, whatever the caller says; `None`: it can be.
    fn never(file: &Path) -> Option<&'static str> {
        if file.extension().is_some_and(|found| found.eq_ignore_ascii_case(project::EXTENSION)) {
            return Some("a project's file is not exported over");
        }
        file.is_dir().then_some("a folder is there")
    }

    /// Refuses `file` where one is there already, unless `replace` says to write over it.
    pub(super) fn free(file: &Path, replace: bool) -> Reply<()> {
        if !replace && file.exists() {
            return Err(CallError::Api(SessionError::Exists));
        }
        Ok(())
    }

    /// `targets` as the command answers them, each with whether a file is there.
    pub(super) fn listed(targets: &[PathBuf]) -> Reply<MaxLen<Vec<ExportTargetOwned>, EXPORT_FILES_MAX>> {
        let target = |path: &PathBuf| {
            let text = MaxLen::new(path.display().to_string()).map_err(|_long| invalid(PATH, "the name of a file is too long"))?;
            Ok(ExportTargetOwned { path: FilePathOwned(text), exists: path.exists() })
        };
        let listed = targets.iter().map(target).collect::<Reply<Vec<_>>>()?;
        MaxLen::new(listed).map_err(|_many| Error::internal("a format names more files than the contract allows").into())
    }

    /// Starts the job that writes `plan` for `actor`.
    pub(super) fn start(session: &Arc<Session>, actor: ActorId, plan: Plan) -> Reply<JobId> {
        let Ok((job, stop)) = session.work.jobs().start(COMMAND, actor, COMPUTING) else {
            let max = u32::try_from(JOBS_MAX).expect("JOBS_MAX fits a u32");
            return Err(CallError::Api(SessionError::Limit { limit: LimitError::TooMany { max } }));
        };
        let task = Arc::clone(session);
        let work = Box::new(move || {
            let captures = task.tapes().captures().clone();
            let written = write(&task, &captures, plan, (job, &stop));
            end(&task, job, written);
        });
        if let Err(error) = session.tasks.blocking(TASK, work) {
            session.work.jobs().end(job, Ended::Failed("no task started"));
            session.note(ChangeKind::Jobs);
            return Err(project::io("exported", &error));
        }
        session.note(ChangeKind::Jobs);
        Ok(job)
    }

    /// Writes `plan` from `captures`, telling job `job` how far it got, until it is done or `stop` is asked.
    fn write(session: &Session, captures: &Captures, plan: Plan, (job, stop): (JobId, &Stop)) -> Result<(), Failed> {
        let Plan { what, mut format, path, replace, origin } = plan;
        let tell = |done: u16, phase: &str| {
            session.work.jobs().progress(job, Permille::new(done), phase);
            session.note(ChangeKind::Jobs);
        };
        let opened =
            sw_export::open(captures, &what, &origin, &session.describers).map_err(|error| Failed::Write(WriteError::Open(error)))?;
        let blame = started(&mut format, stop, &tell)?;
        let ready = sw_export::ready(opened, format, &path).map_err(|error| failed(&blame, error))?;
        if let Some(why) = ready.targets().iter().find_map(|file| never(file)) {
            return Err(Failed::Never(why));
        }
        if !replace && ready.targets().iter().any(|file| file.exists()) {
            return Err(Failed::Exists);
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
        ready.write(&pace).map_err(|error| failed(&blame, error))
    }

    /// Starts the program of `format`, where it has one, unless `stop` is asked first; `tell` hears the phase.
    fn started(format: &mut Chosen, stop: &Stop, tell: &dyn Fn(u16, &str)) -> Result<Blame, Failed> {
        if format.program().is_none() {
            return Ok(Blame::of(format));
        }
        tell(0, STARTING);
        let stop = stop.clone();
        let begun = format.start(Arc::new(move || stop.asked()));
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
    fn end(session: &Session, job: JobId, written: Result<(), Failed>) {
        let why = match written {
            Ok(()) => None,
            Err(Failed::Stopped) => {
                session.work.jobs().end(job, Ended::Cancelled);
                session.note(ChangeKind::Jobs);
                return;
            }
            Err(Failed::Write(error)) => Some(error.to_string()),
            Err(Failed::Program(why)) => Some(why),
            Err(Failed::Exists) => Some(SessionError::Exists.to_string()),
            Err(Failed::Never(why)) => Some(why.to_owned()),
        };
        if let Some(why) = &why {
            crate::marks::export_failed(why);
        }
        session.work.jobs().end(job, why.as_deref().map_or(Ended::Done, Ended::Failed));
        session.note(ChangeKind::Jobs);
    }
}
