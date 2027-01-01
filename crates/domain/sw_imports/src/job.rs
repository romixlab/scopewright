//! An import as a job of its session, and any other work that makes tables ([make]).

use crate::host::{ImportHost, NotBegun};
use crate::running::{Told, share};
use crate::told::job_error;
use core::cell::Cell;
use core::ops::ControlFlow;
use eventfull_core::TypedItemOwned;
use eventfull_store::Store;
use futures_channel::oneshot::{self, Receiver, Sender};
use std::sync::Arc;
use sw_api_types::ActorId;
use sw_data::import::{ImportError, Progress};
use sw_data::tables::{Place, StoreSink};
use sw_items::table_source::{TABLE_FILE_MAX, TABLE_SOURCE_PATH, TableSourceOwned};
use sw_jobs::{Ended, Stop};
use sw_session_api::{ChangeKind, JobId};
use ww_api::prelude::*;
use ww_si::{Permille, Ppm};

/// Every import.
const IMPORTING: Making = Making {
    command: "data.import",
    task: "sw-import",
    doing: "reading the file",
    broke_off: || ImportError::Gone { why: "the import broke off".to_owned() },
    why: job_error,
};

/// Work that makes tables, as the list of jobs tells it.
#[derive(Debug, Clone, Copy)]
pub struct Making {
    /// The command it is listed as.
    pub command: &'static str,
    /// The name of its work, run through [Tasks::computing](sw_session_host::Tasks::computing).
    pub task: &'static str,
    /// What it does.
    pub doing: &'static str,
    /// What it comes to where it ends without an answer, by a fault of the app.
    pub broke_off: fn() -> ImportError,
    /// Why it failed, as the list of jobs tells anyone.
    pub why: fn(&ImportError) -> String,
}

/// What an import came to: the paths of what is listed, or why nothing is.
pub(crate) type Outcome = Result<Vec<String>, ImportError>;
/// Told how far an import is, answers whether it goes on.
pub(crate) type Go<'a> = &'a dyn Fn(Progress) -> ControlFlow<()>;
/// Told which part of the work is done, where that is known, answers whether it goes on.
pub type GoOn<'a> = &'a dyn Fn(Option<Ppm<u32>>) -> ControlFlow<()>;

/// Whether the session of `host` still has the project of `store` open.
pub(crate) fn is_open(host: &dyn ImportHost, store: &Arc<Store>) -> bool {
    Arc::ptr_eq(&host.store(), store)
}

/// Runs `work` as a job of `actor` in the session of `host`, and gives what it comes to. It is for the project of `store`: it
/// does not begin where another is open, and ends once that is closed.
pub(crate) fn begin(
    (host, store): (&Arc<dyn ImportHost>, &Arc<Store>),
    actor: ActorId,
    told: Arc<Told>,
    work: impl FnOnce(&Arc<dyn ImportHost>, Go<'_>) -> Outcome + Send + 'static,
) -> Result<(JobId, Receiver<Outcome>), NotBegun> {
    let work = move |host: &Arc<dyn ImportHost>, go_on: GoOn<'_>| work(host, &|progress| go_on(share(progress)));
    begin_as(IMPORTING, (host, store), (actor, told), work)
}

/// Runs `work` as a job of `actor` in the session of `host`, listed as `making` says. It gives the paths of the tables it
/// listed, and ends as an import does: with its caller, or with the project of `store`.
///
/// # Errors
///
/// [NotBegun]; what goes wrong later is in the job.
pub fn make(
    host: &Arc<dyn ImportHost>,
    store: &Arc<Store>,
    (making, actor): (Making, ActorId),
    work: impl FnOnce(&Arc<dyn ImportHost>, GoOn<'_>) -> Result<Vec<String>, ImportError> + Send + 'static,
) -> Result<JobId, NotBegun> {
    begin_as(making, (host, store), (actor, Told::new()), work).map(|(job, _answer)| job)
}

fn begin_as(
    making: Making,
    (host, store): (&Arc<dyn ImportHost>, &Arc<Store>),
    (actor, told): (ActorId, Arc<Told>),
    work: impl FnOnce(&Arc<dyn ImportHost>, GoOn<'_>) -> Outcome + Send + 'static,
) -> Result<(JobId, Receiver<Outcome>), NotBegun> {
    if !host.goes_on(actor) {
        return Err(NotBegun::Stopped);
    }
    if !is_open(&**host, store) {
        return Err(NotBegun::OtherProject);
    }
    let started = host.work().jobs().start(making.command, actor, making.doing);
    let (job, stop) = started.map_err(|_busy| NotBegun::Busy)?;
    let (answers, answer) = oneshot::channel();
    let (task, store) = (Arc::clone(host), Arc::clone(store));
    let run = move || run(making, (&task, &store), (actor, job, &stop), (&told, answers), work);
    if let Err(error) = host.tasks().computing(making.task, Box::new(run)) {
        let mut jobs = host.work().jobs();
        jobs.end(job, Ended::Cancelled);
        jobs.forget(job);
        return Err(NotBegun::Thread(error));
    }
    host.note(ChangeKind::Jobs);
    Ok((job, answer))
}

fn run(
    making: Making,
    (host, store): (&Arc<dyn ImportHost>, &Arc<Store>),
    (actor, job, stop): (ActorId, JobId, &Stop),
    (told, answers): (&Told, Sender<Outcome>),
    work: impl FnOnce(&Arc<dyn ImportHost>, GoOn<'_>) -> Outcome,
) {
    let mut ending = Ending { making, host, job, outcome: None, answers: Some(answers) };
    let last = Cell::new(None);
    let go = |done: Option<Ppm<u32>>| {
        // asked between two pieces: the analyses get their turns (PLAT-88)
        sw_compute::give_way();
        if stop.asked() || told.stops() || !host.goes_on(actor) || !is_open(&**host, store) {
            return ControlFlow::Break(());
        }
        told.went_on(done);
        let permille = Permille::new(done.and_then(|done| u16::try_from(done.get() / 1000).ok()).unwrap_or(0));
        // asked many times a second, and told where it moved
        if last.replace(Some(permille)) != Some(permille) {
            host.work().jobs().progress(job, permille, making.doing);
            host.note(ChangeKind::Jobs);
        }
        ControlFlow::Continue(())
    };
    let outcome = work(host, &go);
    for path in outcome.iter().flatten() {
        host.listed(path);
    }
    ending.outcome = Some(outcome);
}

/// The end of an import's job. Dropped, it ends the job and gives the answer, also where the import panicked: else the job
/// would run for ever.
struct Ending<'a> {
    making: Making,
    host: &'a Arc<dyn ImportHost>,
    job: JobId,
    /// `None` until its work ended.
    outcome: Option<Outcome>,
    answers: Option<Sender<Outcome>>,
}

impl Drop for Ending<'_> {
    fn drop(&mut self) {
        let outcome = self.outcome.take().unwrap_or_else(|| Err((self.making.broke_off)()));
        let why = match &outcome {
            Err(ImportError::Cancelled) | Ok(_) => None,
            Err(error) => Some((self.making.why)(error)),
        };
        let ended = match (&outcome, &why) {
            (Ok(_), _) => Ended::Done,
            (Err(_), Some(why)) => Ended::Failed(why),
            (Err(_), None) => Ended::Cancelled,
        };
        self.host.work().jobs().end(self.job, ended);
        self.host.note(ChangeKind::Jobs);
        if let Some(answers) = self.answers.take() {
            // a caller gone meanwhile finds the end in the list of the jobs
            answers.send(outcome).ok();
        }
    }
}

/// Where a table for `actor`, read from the file named `file`, goes: into the project of `store`, at `place`, as long as its
/// disk has room.
pub(crate) fn sink((host, store): (&Arc<dyn ImportHost>, &Arc<Store>), actor: ActorId, file: &str, place: Place) -> StoreSink {
    let disk = Arc::clone(host);
    let room = move || Ok(disk.room());
    let mut maker = host.maker(actor);
    maker.record.application = source_item(file);
    StoreSink::new(store, place, maker).with_room(room)
}

/// The name of the file as the run's record keeps it, cut to what fits; `None` for a text without one.
fn source_item(file: &str) -> Option<TypedItemOwned> {
    if file.is_empty() {
        return None;
    }
    let start = file.get(..file.floor_char_boundary(TABLE_FILE_MAX))?;
    let source = TableSourceOwned { file: MaxLen::new(start.to_owned()).ok()? };
    let value = source.to_ww_bytes_owned().ok()?;
    Some(TypedItemOwned { ty: sw_items::type_ref_owned(TABLE_SOURCE_PATH), value })
}
