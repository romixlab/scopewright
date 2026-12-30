//! A sound file read into the session as a job (FILE-2): its run is prepared at once, its samples come from the app's own
//! reader in the worker's process (DATA-15) and go into the store outside the tapes' lock, where nothing shows them. Once
//! the file is read, one entry of the caller puts its run on its tape, so one undo takes the import back.
//!
//! A file placed onto a track it widens (FILE-10) has the job first write each run the track shows anew, as the wider type.
//! The same entry puts the copies in the places of those runs, under one lock of the tapes: the lane never shows a run of
//! another type. Each analysis lane computes its part over a copy anew.
//!
//! A session asked to spill first moves its data to disk before the samples go in, so RAM holds only the store's
//! pieces in flight. `session.jobs.cancel` stops the read between blocks. A read that was stopped or failed takes back what
//! it wrote, and what a crash leaves goes when the project opens again.
//!
//! A damaged file gives its good part: the phase the job ends in says what is missing.

use crate::SoundSession;
use crate::marks;
use crate::sound::{Found, NOT_OPENED, Start};
use core::cell::Cell;
use core::ops::ControlFlow;
#[cfg(not(target_arch = "wasm32"))]
use futures_lite::future::block_on;
use std::sync::Arc;
use sw_api_types::eventfull_core::TypedItemOwned;
use sw_api_types::{LimitError, RunId, SessionTime, TAPE_NAME_MAX, TrackId};
use sw_calls::Who;
use sw_data::import::{ImportError, Importer, Recorded, RestOwned};
use sw_imports::SourceFile;
use sw_items::tape::FILE_NAME_MAX;
use sw_jobs::{Ended, Stop};
use sw_modules::ReaderModule;
use sw_session::{Arrived, FileImport, Import, ImportRun, ItemError, Joins, TapeError};
use sw_session_api::{ChangeKind, JOBS_MAX, JobId, READ_BUT, SessionError};
use sw_session_host::calls::tape_error;
use sw_session_host::host::Tasks;
#[cfg(not(target_arch = "wasm32"))]
use sw_session_host::host::blocking;
use sw_sound::{ImportFault, NewRun, SoundError, SoundImport, Stored, TrackSound, Written};
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::prefix::Milli;
use ww_si::units::Ratio;
use ww_si::units::Sample;
use ww_si::{Count, Fixed, Range};

/// The name of a read's task.
pub const TASK: &str = "sw-sound-read";
/// The name of the thread that waits for the reader and the store.
const FILE_TASK: &str = "sw-sound-file";
/// How long a turn on a page writes what the store has queued.
#[cfg(target_arch = "wasm32")]
const WRITES_MAX: core::time::Duration = core::time::Duration::from_millis(4);
/// The job's phase while the session spills to disk.
pub(crate) const SPILLING: &str = "spilling";
/// The job's phase while the file is read.
pub(crate) const READING: &str = "reading";

/// What a session command answers.
type Reply<T> = Result<T, CallError<SessionError>>;

/// Who reads the file.
pub struct Readers {
    /// Starts their process.
    pub importer: Importer,
    /// The modules of readers in use.
    pub in_use: Vec<ReaderModule>,
}

/// A sound file to read into the session, and where it goes.
pub(crate) struct Plan {
    /// The file, as its reader found it.
    pub(crate) found: Found,
    /// The name of its track: its file's, or the earlier file's whose track it is a layer of.
    pub(crate) name: MaxLen<String, TAPE_NAME_MAX>,
    /// Its file's name, which its run keeps (FILE-4).
    pub(crate) file: MaxLen<String, FILE_NAME_MAX>,
    /// The track of an earlier file it is a layer of (FILE-4).
    pub(crate) layer: Option<TrackId>,
    /// The tape its run joins.
    pub(crate) joins: Joins,
    /// Where its first sample goes, and what dates its run there.
    pub(crate) start: Start,
    /// How its track stores a sample: as the file does, or as the track it is a layer of holds both (FILE-4, FILE-10).
    pub(crate) stored: Stored,
    /// The runs of the track it is a layer of, oldest first, to write anew as `stored` (FILE-10).
    pub(crate) rewrites: Vec<Rewrite>,
    /// Whether the session spills to disk before the samples go in.
    pub(crate) spill_first: bool,
    /// The command that asked for it, the job's path.
    pub(crate) command: &'static str,
}

/// A run of the track a file is placed onto, to write anew as the track's wider type (FILE-10).
pub(crate) struct Rewrite {
    /// The run.
    pub(crate) run: RunId,
    /// Its sound, as the store holds it.
    pub(crate) sound: TrackSound,
    /// Where its first sample stands.
    pub(crate) start: SessionTime,
    /// What its file said of itself, which the copy's record keeps.
    pub(crate) source: Option<TypedItemOwned>,
    /// Whether it shows over its own span alone, a layer over the runs before it, rather than over its whole track.
    pub(crate) layer: bool,
}

/// Begins the import of `plan`'s file in `session` for `who` and starts the job in which `readers` read it. The run has its id at once.
///
/// # Errors
///
/// [SessionError::Limit] when every job of the session runs; the tapes' errors when there is no room for the run.
pub(crate) fn start<S: SoundSession>(session: &Arc<S>, who: Who, (plan, readers): (Plan, Readers)) -> Reply<(JobId, RunId)> {
    let about = plan.found.sound.about().cloned();
    let (import, run) = session.tapes().begin_import(&plan.joins, about, plan.start.at).map_err(tape_error)?;
    let id = run.run;
    let phase = if plan.spill_first { SPILLING } else { READING };
    let started = session.work().jobs().start(plan.command, who.id, phase);
    let Ok((job, stop)) = started else {
        return Err(CallError::Api(SessionError::Limit { limit: LimitError::TooMany { max: JOBS_MAX as u32 } }));
    };
    let task = Arc::clone(session);
    let work = Box::pin(async move {
        if plan.spill_first && !spilled(&task, (job, &stop)).await {
            return;
        }
        let (reads, tasks) = (Arc::clone(&task), Arc::clone(&task.tasks()));
        let work = async move || read(&reads, (plan, &readers), (&who, import, run), (job, &stop)).await;
        if let Err(error) = aside(&*tasks, work).await {
            marks::sound_failed(NOT_OPENED, &error);
            end(&*task, job, Ended::Failed(&error.to_string()));
        }
    });
    if let Err(error) = session.tasks().spawn(TASK, work) {
        // the work was dropped with its import, which took itself back
        marks::sound_failed(NOT_OPENED, &error);
        session.work().jobs().end(job, Ended::Failed("no task started"));
    }
    session.note(ChangeKind::Jobs);
    Ok((job, id))
}

/// Spills `session` to disk before the job's samples go in, unless the job was cancelled; whether the read goes on.
pub(crate) async fn spilled<S: SoundSession>(session: &Arc<S>, (job, stop): (JobId, &Stop)) -> bool {
    if stop.asked() {
        return true;
    }
    if let Err(error) = session.spill(sw_session_api::SpillWhy::Opened).await {
        marks::sound_failed(NOT_OPENED, &error);
        end(&**session, job, Ended::Failed(&error.to_string()));
        return false;
    }
    progress(&**session, job, Done::bounded(0), READING);
    true
}

/// Runs `work` where it may take as long as it needs: on a thread of its own.
///
/// # Errors
///
/// As [blocking].
#[cfg(not(target_arch = "wasm32"))]
pub(crate) async fn aside(tasks: &dyn Tasks, work: impl AsyncFnOnce() + Send + 'static) -> Result<(), Error> {
    blocking(tasks, FILE_TASK, move || block_on(work())).await
}

/// Runs `work` in turns with the page, which has no other thread.
///
/// # Errors
///
/// When it ended without an answer.
#[cfg(target_arch = "wasm32")]
pub(crate) async fn aside(_: &dyn Tasks, work: impl AsyncFnOnce() + 'static) -> Result<(), Error> {
    let (answer, answered) = futures_channel::oneshot::channel();
    sw_session_host::page::spawn_turns(async move {
        let mut work = core::pin::pin!(work());
        core::future::poll_fn(|cx| {
            // the window writes only while it draws, and work that waits for room gives it nothing to draw
            sw_capture::eventfull_store::write_queued(WRITES_MAX);
            work.as_mut().poll(cx)
        })
        .await;
        // a session gone meanwhile wants no answer
        answer.send(()).ok();
    });
    answered
        .await
        .map_err(|gone| Error::internal(format!("{FILE_TASK} ended without an answer: {gone}")))
}

/// Has the readers take the file that was `found` into `sound`; `go` stops it.
async fn read_file(
    readers: &Readers,
    (source, recorded): (&mut SourceFile, Recorded<'_>),
    sound: &mut SoundImport,
    go: &dyn Fn() -> ControlFlow<()>,
) -> Result<RestOwned, ImportError> {
    let Readers { importer, in_use } = readers;
    #[cfg(not(target_arch = "wasm32"))]
    return importer.read_recordings(in_use, source, recorded, sound, &|_| go());
    #[cfg(target_arch = "wasm32")]
    {
        let turns = sw_session_host::page::since_start();
        importer.read_recordings_in_turns(in_use, source, recorded, sound, (&|_| go(), turns)).await
    }
}

/// Runs the job of `who`: has the file and the copies of the runs it widens written, shows them, and computes the analyses of
/// the lanes they lie on (TL-244).
async fn read<S: SoundSession>(
    session: &Arc<S>,
    (plan, readers): (Plan, &Readers),
    (who, import, run): (&Who, FileImport, ImportRun),
    (job, stop): (JobId, &Stop),
) {
    match taken(session, (plan, readers), (who, import, run), (job, stop)).await {
        Ok(missing) => {
            sw_jobs::fill(session, who.id);
            tell_missing(&**session, job, missing.as_deref());
            end(&**session, job, Ended::Done);
        }
        Err(halt) => halt.end(&**session, job),
    }
}

/// What tells the bytes free on the disk that `session` writes to; a page has no disk.
pub(crate) fn room_of<S: SoundSession>(session: &Arc<S>) -> impl Fn() -> Option<sw_settings::Bytes> + Send + Sync + 'static {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let disk = Arc::clone(session);
        move || disk.free()
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = session;
        || None
    }
}

/// Takes the file of `plan` in and shows it as one entry of `who`; gives what of it is missing. Whatever ends it before
/// that takes back what was written.
async fn taken<S: SoundSession>(
    session: &Arc<S>,
    (plan, readers): (Plan, &Readers),
    (who, mut import, run): (&Who, FileImport, ImportRun),
    (job, stop): (JobId, &Stop),
) -> Result<Option<String>, Halt> {
    let Plan { mut found, name, file, layer, joins, start, stored, rewrites, .. } = plan;
    let mut sound = SoundImport::new(Arc::clone(import.captures().store()), import.name(), room_of(session));
    let of_file = found.sound.samples();
    let total = of_file.map(|file| rewrites.iter().fold(file, |sum, rewrite| sum + rewrite.sound.samples()));
    let progress = Progress {
        session: &**session,
        job,
        stop,
        total,
        written: sound.progress(),
        told: Cell::new(None),
    };
    for rewrite in &rewrites {
        let copy = session.tapes().import_copy(&mut import, rewrite.run, (rewrite.source.clone(), rewrite.start));
        let copy = new_run(copy.map_err(Halt::Tape)?, (&name, stored));
        sound.copy(&rewrite.sound, copy, &mut || progress.pace()).map_err(Halt::Import)?;
    }
    sound.expect(found.sound.clone(), new_run(run, (&name, stored)));
    let recorded = Recorded { read_as: &found.read_as, looked: &found.looked };
    let read = read_file(readers, (&mut found.source, recorded), &mut sound, &|| progress.pace()).await;
    let rest = read.map_err(|error| sound.fault().map_or(Halt::Read(error), Halt::Import))?;
    let mut arrived = sound
        .written()
        .iter()
        .zip(rewrites.iter().map(|rewrite| rewrite.layer).chain([layer.is_some()]))
        .map(arrived);
    let copies: Vec<Arrived> = arrived.by_ref().take(rewrites.len()).collect();
    let new = arrived.next().ok_or(Halt::Import(ImportFault::Other("no sound")))?;
    // its hold on the store goes first: a run that is still written to cannot be taken back
    drop(sound);
    let brought = Import { copies: &copies, file: Some(file), dated: start.dated };
    let shown = session.edit_as(who, |tapes, by| tapes.finish_import(by, import, (new, joins, brought)));
    session.note(ChangeKind::Entry(shown.map_err(Halt::Item)?.entry));
    let said = [&found.looked.found.left_out, &rest.left_out].into_iter().flatten().map(|left| left.text.as_str());
    let noted = [&found.looked.found.notes, &rest.notes].into_iter().flatten().map(|note| note.text.as_str());
    Ok(sw_sound_files::in_few_words(&said.chain(noted).collect::<Vec<_>>()))
}

/// The run `run` of a sound whose track is called `name` and stores its samples as `stored`.
fn new_run(run: ImportRun, (name, stored): (&str, Stored)) -> NewRun {
    NewRun {
        record: run.record,
        options: run.options,
        clock: run.clock,
        name: name.to_owned(),
        stored,
    }
}

/// `written`, which lies over the runs before it alone where it `is_layer`.
fn arrived((written, is_layer): (&Written, bool)) -> Arrived {
    Arrived {
        run: written.run,
        tracks: vec![written.track],
        span: written.span,
        layer: is_layer,
    }
}

/// How far a job's writes got, which it tells as its progress.
struct Progress<'a, S, W> {
    session: &'a S,
    job: JobId,
    stop: &'a Stop,
    /// The samples of every write, each with every channel; none where the file does not say its length.
    total: Option<Count<Sample, u64>>,
    /// The samples written so far.
    written: W,
    /// The progress told last.
    told: Cell<Option<Done>>,
}

impl<S: SoundSession, W: Fn() -> Count<Sample, u64>> Progress<'_, S, W> {
    /// Tells how far the writes got, unless the job was cancelled: then it breaks.
    fn pace(&self) -> ControlFlow<()> {
        if self.stop.asked() {
            return ControlFlow::Break(());
        }
        let done = permille((self.written)(), self.total);
        if self.told.replace(Some(done)) != Some(done) {
            progress(self.session, self.job, done, READING);
        }
        ControlFlow::Continue(())
    }
}

/// Why a job stopped before its end.
pub(crate) enum Halt {
    /// A run was not begun.
    Tape(TapeError),
    /// The project does not take the import.
    Item(ItemError),
    /// The samples were not written, or a copy was stopped.
    Import(ImportFault),
    /// The file was not read, or its reading was stopped.
    Read(ImportError),
    /// The file holds nothing that can be shown, for this reason.
    #[cfg(not(target_arch = "wasm32"))]
    Empty(&'static str),
}

impl Halt {
    /// Ends job `job` of `session`: cancelled where it was stopped, else failed.
    pub(crate) fn end<S: SoundSession>(self, session: &S, job: JobId) {
        let error: &dyn core::error::Error = match &self {
            Self::Import(ImportFault::Sound(SoundError::Stopped)) | Self::Read(ImportError::Cancelled) => {
                return end(session, job, Ended::Cancelled);
            }
            Self::Import(error) => error,
            Self::Read(error) => error,
            Self::Tape(error) => error,
            Self::Item(error) => error,
            #[cfg(not(target_arch = "wasm32"))]
            Self::Empty(why) => return end(session, job, Ended::Failed(why)),
        };
        marks::sound_failed(NOT_OPENED, error);
        end(session, job, Ended::Failed(&error.to_string()));
    }
}

/// How much of a job is done, in thousandths: 0 to 1000.
pub(crate) type Done = Fixed<Ratio, Milli, u16, Range<0, 1000>>;

/// How much of `total` `written` is, in thousandths; none while the file does not say its length.
pub(crate) fn permille<U>(written: Count<U, u64>, total: Option<Count<U, u64>>) -> Done {
    let Some(total) = total.filter(|total| total.get() > 0) else {
        return Done::bounded(0);
    };
    let done = u128::from(written.get().min(total.get())) * 1000 / u128::from(total.get());
    Done::try_new(u16::try_from(done).unwrap_or(1000)).unwrap_or(Done::bounded(1000))
}

/// Notes that job `job` got `done` of its work, in `phase`.
pub(crate) fn progress<S: SoundSession>(session: &S, job: JobId, done: Done, phase: &str) {
    session.work().jobs().progress(job, done.unbounded(), phase);
    session.note(ChangeKind::Jobs);
}

/// Says in the phase of `job` what of its file, read to its end, is `missing`; nothing for a whole file.
pub(crate) fn tell_missing<S: SoundSession>(session: &S, job: JobId, missing: Option<&str>) {
    if let Some(missing) = missing {
        marks::sound_incomplete(missing);
        progress(session, job, Done::bounded(1000), &format!("{READ_BUT}{missing}"));
    }
}

/// Ends job `job` as `ended`.
pub(crate) fn end<S: SoundSession>(session: &S, job: JobId, ended: Ended<'_>) {
    session.work().jobs().end(job, ended);
    session.note(ChangeKind::Jobs);
}
