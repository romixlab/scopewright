//! An import as a job of its session.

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
use sw_data::tables::{Place, StoreSink, StoredAt};
use sw_items::table_source::{TABLE_FILE_MAX, TABLE_SOURCE_PATH, TableSourceOwned};
use sw_jobs::{Ended, Stop};
use sw_session_api::{ChangeKind, JobId};
use ww_api::prelude::*;
use ww_si::Permille;

/// The command every import is listed as.
const IMPORTING: &str = "data.import";
/// The name of its work, run through [Tasks::blocking](sw_session_host::Tasks::blocking).
const TASK: &str = "sw-import";
/// What it does.
const READING: &str = "reading the file";

/// What an import came to: the tables that are listed, or why none is.
pub(crate) type Outcome = Result<Vec<StoredAt>, ImportError>;
/// Told how far an import is, answers whether it goes on.
pub(crate) type Go<'a> = &'a dyn Fn(Progress) -> ControlFlow<()>;

/// Whether the session of `host` still has the project of `store` open.
fn is_open(host: &dyn ImportHost, store: &Arc<Store>) -> bool {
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
    if !host.goes_on(actor) {
        return Err(NotBegun::Stopped);
    }
    if !is_open(&**host, store) {
        return Err(NotBegun::OtherProject);
    }
    let started = host.work().jobs().start(IMPORTING, actor, READING);
    let (job, stop) = started.map_err(|_busy| NotBegun::Busy)?;
    let (answers, answer) = oneshot::channel();
    let (task, store) = (Arc::clone(host), Arc::clone(store));
    let run = move || run((&task, &store), (actor, job, &stop), (&told, answers), work);
    if let Err(error) = host.tasks().blocking(TASK, Box::new(run)) {
        let mut jobs = host.work().jobs();
        jobs.end(job, Ended::Cancelled);
        jobs.forget(job);
        return Err(NotBegun::Thread(error));
    }
    host.note(ChangeKind::Jobs);
    Ok((job, answer))
}

fn run(
    (host, store): (&Arc<dyn ImportHost>, &Arc<Store>),
    (actor, job, stop): (ActorId, JobId, &Stop),
    (told, answers): (&Told, Sender<Outcome>),
    work: impl FnOnce(&Arc<dyn ImportHost>, Go<'_>) -> Outcome,
) {
    let mut ending = Ending { host, job, outcome: None, answers: Some(answers) };
    let last = Cell::new(None);
    let go = |progress: Progress| {
        if stop.asked() || told.stops() || !host.goes_on(actor) || !is_open(&**host, store) {
            return ControlFlow::Break(());
        }
        let done = share(progress);
        told.went_on(done);
        let permille = Permille::new(done.and_then(|done| u16::try_from(done.get() / 1000).ok()).unwrap_or(0));
        // asked many times a second, and told where it moved
        if last.replace(Some(permille)) != Some(permille) {
            host.work().jobs().progress(job, permille, READING);
            host.note(ChangeKind::Jobs);
        }
        ControlFlow::Continue(())
    };
    let outcome = work(host, &go);
    for table in outcome.iter().flatten() {
        host.listed(&table.path);
    }
    ending.outcome = Some(outcome);
}

/// The end of an import's job. Dropped, it ends the job and gives the answer, also where the import panicked: else the job
/// would run for ever.
struct Ending<'a> {
    host: &'a Arc<dyn ImportHost>,
    job: JobId,
    /// `None` until its work ended.
    outcome: Option<Outcome>,
    answers: Option<Sender<Outcome>>,
}

impl Drop for Ending<'_> {
    fn drop(&mut self) {
        let broke_off = || Err(ImportError::Gone { why: "the import broke off".to_owned() });
        let outcome = self.outcome.take().unwrap_or_else(broke_off);
        let why = match &outcome {
            Err(ImportError::Cancelled) | Ok(_) => None,
            Err(error) => Some(job_error(error)),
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
