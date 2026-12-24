//! `session.exports`: the data of the caller's session written to files of other programs (FILE-15). What a table
//! holds and how a format words it is [sw_export]'s; here are the settings in force, the path and the job.

use super::{Reply, SessionArea};
use crate::calls::tape_error;
use crate::lock::locked;
use crate::process::Process;
use crate::state::Session;
use std::sync::Arc;
use sw_api_types::TrackId;
use sw_export::{OpenError, Options, Origin, TextError, WriteError, Writer};
use sw_items::export::ExportSettings;
use sw_session_api::{
    ChangeKind, EXPORT_FORMAT_ID_MAX, EXPORT_FORMATS_MAX, EXPORT_OFFERS_MAX, EXPORT_TEXT_MAX, ExportDefaults, ExportFormatOwned,
    ExportOfferOwned, ExportPreviewOwned, ExportRefused, ExportWhatOwned, FilePathOwned, JobId, SessionError,
};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;

/// The name of an export's work, run through [Tasks::blocking](crate::Tasks::blocking).
const TASK: &str = "sw-export";
/// The format the project's settings are checked against: it uses every one of them.
const CHECKED: &str = "csv";

/// The `exports` level of `session`, as [Commands](crate::Commands) serves it.
pub struct ExportsLevel<'a> {
    /// The area it is a level of, whose helpers it shares.
    area: SessionArea<'a>,
}

impl<'a> ExportsLevel<'a> {
    pub(super) fn new(process: &'a Arc<Process>) -> Self {
        Self { area: SessionArea::new(process) }
    }

    /// The format called `id`, and how it writes with `settings` over those of `session`'s project and the program.
    fn how(&self, session: &Session, id: &str, settings: ExportSettings) -> Reply<(Writer, Options)> {
        let format = sw_export::format(id).ok_or_else(|| refused(ExportRefused::UnknownFormat))?;
        let project = session.tapes().export_settings();
        let under = sw_export::known(project).over(self.program());
        let options = sw_export::options(sw_export::known(settings).over(under), format.info()).map_err(refused)?;
        Ok((format, options))
    }

    /// The program's settings.
    fn program(&self) -> ExportSettings {
        sw_export::program(&locked(&self.area.process.exports))
    }
}

impl sw_session_api::exports::Exports for ExportsLevel<'_> {
    async fn formats(&self, _cx: &CallContext) -> Reply<MaxLen<Vec<ExportFormatOwned>, EXPORT_FORMATS_MAX>> {
        Ok(MaxLen::new(sw_export::formats()).expect("sw_export holds at most EXPORT_FORMATS_MAX"))
    }

    async fn offers(&self, cx: &CallContext, track: TrackId) -> Reply<MaxLen<Vec<ExportOfferOwned>, EXPORT_OFFERS_MAX>> {
        let captures = self.area.session(cx).tapes().captures().clone();
        Ok(MaxLen::new(sw_export::offers(&captures, track)).expect("a kind in each format is at most EXPORT_OFFERS_MAX"))
    }

    async fn defaults(&self, cx: &CallContext) -> Reply<ExportDefaults> {
        let project = self.area.session(cx).tapes().export_settings();
        Ok(ExportDefaults { program: self.program(), project })
    }

    async fn set_project_settings(&self, cx: &CallContext, settings: ExportSettings) -> Reply<()> {
        let session = self.area.session(cx);
        let format = sw_export::format(CHECKED).ok_or_else(|| Error::internal("the CSV writer is gone"))?;
        sw_export::options(sw_export::known(settings).over(self.program()), format.info()).map_err(refused)?;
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
        settings: ExportSettings,
    ) -> Reply<ExportPreviewOwned> {
        let session = self.area.session(cx);
        let (format, options) = self.how(&session, &format, settings)?;
        let captures = session.tapes().captures().clone();
        let origin = origin(&session, &what);
        let work = move || {
            let opened = sw_export::open(&captures, &what, &origin).map_err(not_opened)?;
            sw_export::preview(opened, format, options).map_err(not_written)
        };
        crate::host::blocking(&*session.tasks, TASK, work).await?
    }

    async fn text(&self, cx: &CallContext, what: ExportWhatOwned, settings: ExportSettings) -> Reply<MaxLen<String, EXPORT_TEXT_MAX>> {
        let session = self.area.session(cx);
        let (_, options) = self.how(&session, sw_export::TEXT_FORMAT, settings)?;
        let captures = session.tapes().captures().clone();
        let origin = origin(&session, &what);
        let work = move || {
            let opened = sw_export::open(&captures, &what, &origin).map_err(not_opened)?;
            sw_export::text(opened, options).map_err(|error| match error {
                TextError::TooLong(why) => refused(why),
                TextError::Export(error) => not_written(error),
            })
        };
        crate::host::blocking(&*session.tasks, TASK, work).await?
    }

    #[cfg_attr(target_arch = "wasm32", expect(unused_variables, reason = "the browser writes no files by path"))]
    async fn start(
        &self,
        cx: &CallContext,
        what: ExportWhatOwned,
        format: MaxLen<String, EXPORT_FORMAT_ID_MAX>,
        settings: ExportSettings,
        path: FilePathOwned,
        replace: bool,
    ) -> Reply<JobId> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let session = self.area.session(cx);
            let (format, options) = self.how(&session, &format, settings)?;
            sw_export::check(session.tapes().captures(), &what, format).map_err(not_opened)?;
            let path = job::file(self.area.process, cx, (&path.0, format.info().extension), replace)?;
            let origin = origin(&session, &what);
            job::start(&session, self.area.me(cx)?, job::Plan { what, format, options, path, replace, origin })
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

/// The answer to an export whose rows were not worded.
fn not_written(error: WriteError) -> CallError<SessionError> {
    match error {
        WriteError::Open(error) => not_opened(error),
        error @ WriteError::Export(_) => Error::internal(error.to_string()).into(),
    }
}

/// The export to a file, as a job of the session.
#[cfg(not(target_arch = "wasm32"))]
mod job {
    use super::{Reply, TASK};
    use crate::calls::invalid;
    use crate::lock::locked;
    use crate::process::Process;
    use crate::project;
    use crate::state::Session;
    use core::ops::ControlFlow;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU16, Ordering};
    use sw_api_types::{ActorId, LimitError};
    use sw_capture::Captures;
    use sw_export::{ExportError, Options, Origin, Progress, WriteError, Writer};
    use sw_jobs::{Ended, Stop};
    use sw_session_api::{ChangeKind, ExportWhatOwned, JOBS_MAX, JobId, SessionError};
    use wire_weaver::CallContext;
    use wire_weaver::call::{CallError, Error};
    use ww_si::Permille;

    /// The command, as the job names it.
    const COMMAND: &str = "session.exports.start";
    /// The job's phase while the data is read and computed.
    const COMPUTING: &str = "computing";
    /// The job's phase while the file is written.
    const WRITING: &str = "writing";
    /// The argument `path` of the command.
    const PATH: u8 = 3;

    /// An export to write.
    pub(super) struct Plan {
        pub(super) what: ExportWhatOwned,
        pub(super) format: Writer,
        pub(super) options: Options,
        /// The file, resolved for the caller.
        pub(super) path: PathBuf,
        /// Whether a file there is written over.
        pub(super) replace: bool,
        pub(super) origin: Origin,
    }

    /// Why an export left no file.
    enum Failed {
        Write(WriteError),
        /// A file appeared at the path while the export ran.
        Exists,
    }

    /// The file `path` names for the caller of `cx` to write, a relative one in the projects folder, with `extension`
    /// where it has none. A project's file is never written over, whatever `replace` says.
    pub(super) fn file(process: &Process, cx: &CallContext, (path, extension): (&str, &str), replace: bool) -> Reply<PathBuf> {
        let folders = locked(&process.folders).clone().ok_or_else(|| Error::unavailable(project::NO_FILES))?;
        let by = (cx, sw_actors::Access::Write);
        // A person's path comes back as given; a relative one never means the folder the app was started in.
        let file = folders.projects().join(project::file_named(&folders, &process.actors, by, (path, extension))?);
        if file.extension().is_some_and(|found| found.eq_ignore_ascii_case(project::EXTENSION)) {
            return Err(invalid(PATH, "a project's file is not exported over"));
        }
        if file.is_dir() {
            return Err(invalid(PATH, "a folder is there"));
        }
        if !replace && file.exists() {
            return Err(CallError::Api(SessionError::Exists));
        }
        Ok(file)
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
            let written = write(&task, &captures, &plan, (job, &stop));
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
    fn write(session: &Session, captures: &Captures, plan: &Plan, (job, stop): (JobId, &Stop)) -> Result<(), Failed> {
        let opened = sw_export::open(captures, &plan.what, &plan.origin).map_err(|error| Failed::Write(WriteError::Open(error)))?;
        if !plan.replace && plan.path.exists() {
            return Err(Failed::Exists);
        }
        let told = AtomicU16::new(0);
        let pace = |progress: Progress| {
            if stop.asked() {
                return ControlFlow::Break(());
            }
            let done = permille(progress);
            if told.swap(done, Ordering::Relaxed) != done {
                session.work.jobs().progress(job, Permille::new(done), WRITING);
                session.note(ChangeKind::Jobs);
            }
            ControlFlow::Continue(())
        };
        sw_export::write(opened, plan.format, plan.options, &plan.path, &pace).map_err(Failed::Write)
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
            Err(Failed::Write(WriteError::Export(ExportError::Stopped))) => {
                session.work.jobs().end(job, Ended::Cancelled);
                session.note(ChangeKind::Jobs);
                return;
            }
            Err(Failed::Write(error)) => Some(error.to_string()),
            Err(Failed::Exists) => Some(SessionError::Exists.to_string()),
        };
        if let Some(why) = &why {
            crate::marks::export_failed(why);
        }
        session.work.jobs().end(job, why.as_deref().map_or(Ended::Done, Ended::Failed));
        session.note(ChangeKind::Jobs);
    }
}
