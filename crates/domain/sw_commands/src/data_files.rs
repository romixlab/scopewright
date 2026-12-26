//! `data.read_file`, `put_file`, `set`, `remove` and `take_out`: the files of the caller's project, and what is done to an
//! entry of any kind (DATA-2).
//!
//! What they do is [sw_data::files]', [sw_data::edit]'s and [sw_data::disk]'s. Here is who calls, on which project, where the
//! files go, and a thread that may wait for the disk.

use crate::actors::caller;
use crate::data_tables::{Reply, TABLE_TASK, changed, check_place, connected, free, writes_as};
use crate::process::Process;
use crate::state::Session;
use std::sync::Arc;
use sw_api_types::{DataPathOwned, DataRefOwned, EntryRef};
use sw_capture::eventfull_store::Store;
use sw_data_api::{EntryChangeOwned, FilePartOwned, NewPartOwned, PartWanted};
use sw_session_api::ChangeKind;
use sw_session_host::calls::connection;
use sw_session_host::host::blocking;
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_si::Bytes;

/// Gives up the files that connections which left were putting in.
pub(crate) fn end_left(process: &Process, session: &Session) {
    session.moving.end_gone(connected(process));
}

fn store(session: &Session) -> Arc<Store> {
    Arc::clone(session.tapes().captures().store())
}

pub(crate) async fn read(process: &Process, cx: &CallContext, at: DataRefOwned, wanted: PartWanted) -> Reply<FilePartOwned> {
    check_place(&at)?;
    let session = process.session(cx)?;
    let (store, reads) = (store(&session), session.moving.reads());
    let part = move || reads.part(&store, &at, wanted);
    blocking(&*session.tasks, TABLE_TASK, part).await?.map_err(CallError::Api)
}

pub(crate) async fn put(process: &Process, cx: &CallContext, part: NewPartOwned) -> Reply<Bytes<u64>> {
    let session = process.session(cx)?;
    let me = caller(&process.actors, cx)?;
    let by = writes_as(&session, me.id, me.kind);
    let keep = locked(&process.settings).settings_of(session.id).data.keep_free;
    let (of, path) = (Arc::clone(&session), part.path.clone());
    let from = u64::from(connection(cx).0);
    let work = move || {
        sw_data::disk::room(free(&of), keep, sw_data::files::adds(&part))?;
        of.moving.puts(&store(&of)).take(from, by, &part)
    };
    let taken = blocking(&*session.tasks, TABLE_TASK, work).await?.map_err(CallError::Api)?;
    if taken.entry.is_some() {
        changed(&session, path.0.as_str());
    } else {
        // the caller may have gone before its file was begun
        end_left(process, &session);
    }
    Ok(taken.next)
}

/// Counts `made` as an unsaved change of `session`, and tells who follows the project.
fn edited(session: &Session, made: EntryRef) {
    if let EntryRef::Project(entry) = made {
        session.change_tapes(|tapes| tapes.note_unsaved(entry));
    }
    session.note(ChangeKind::Data);
}

pub(crate) async fn set(process: &Process, cx: &CallContext, path: DataPathOwned, change: EntryChangeOwned) -> Reply<()> {
    let session = process.session(cx)?;
    let me = caller(&process.actors, cx)?;
    let by = writes_as(&session, me.id, me.kind);
    let store = store(&session);
    let work = move || sw_data::edit::set(&store, by, path.0.as_str(), &change);
    let made = blocking(&*session.tasks, TABLE_TASK, work).await?.map_err(CallError::Api)?;
    if let Some(made) = made {
        edited(&session, made);
    }
    Ok(())
}

pub(crate) async fn remove(process: &Process, cx: &CallContext, paths: Vec<DataPathOwned>) -> Reply<()> {
    let session = process.session(cx)?;
    let me = caller(&process.actors, cx)?;
    let by = writes_as(&session, me.id, me.kind);
    let store = store(&session);
    let work = move || sw_data::edit::remove(&store, by, paths.iter().map(|path| path.0.as_str()));
    let made = blocking(&*session.tasks, TABLE_TASK, work).await?.map_err(CallError::Api)?;
    if let Some(made) = made {
        edited(&session, made);
    }
    Ok(())
}

/// The browser writes no files by path.
#[cfg(target_arch = "wasm32")]
pub(crate) async fn take_out(_process: &Process, _cx: &CallContext, _what: sw_data_api::TakeOutOwned) -> Reply<sw_session_api::JobId> {
    Err(wire_weaver::call::Error::unavailable(crate::project::NO_FILES).into())
}

/// The browser starts no program.
#[cfg(target_arch = "wasm32")]
pub(crate) async fn open_outside(_process: &Process, _cx: &CallContext, _at: DataRefOwned) -> Reply<()> {
    Err(wire_weaver::call::Error::unavailable(crate::project::NO_FILES).into())
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) use out::{Opener, open_outside, take_out};

#[cfg(not(target_arch = "wasm32"))]
mod out {
    use super::{Reply, caller, check_place, store};
    use crate::data_asks::{self, TAKING_OUT};
    use crate::gate::BindingKey;
    use crate::process::Process;
    use crate::state::Session;
    use core::ops::ControlFlow;
    use std::path::PathBuf;
    use std::sync::Arc;
    use sw_api_types::LimitError;
    use sw_data::disk::{NotOut, Taking};
    use sw_data_api::{DataError, DiskError, TakeOutOwned};
    use sw_jobs::{Ended, Stop};
    use sw_session_api::{ChangeKind, JOBS_MAX, JobId};
    use sw_session_host::host::blocking;
    use sw_session_host::lock::locked;
    use wire_weaver::CallContext;
    use wire_weaver::authorize::Access;
    use wire_weaver::call::{CallError, Error};
    use ww_si::Permille;

    /// What the job says it does.
    const WRITING: &str = "writing the files";

    /// The name of the job's thread, run through [Tasks::blocking](sw_session_host::Tasks::blocking).
    const OUT_TASK: &str = "sw-data-out";

    /// Why a call ends whose instruction files no person allowed.
    const NOT_ALLOWED: &str = "a person must allow a file that agents follow as instructions";

    fn disk(why: DiskError) -> DataError {
        DataError::Disk { why }
    }

    pub(crate) async fn take_out(process: &Process, cx: &CallContext, what: TakeOutOwned) -> Reply<JobId> {
        let me = caller(&process.actors, cx)?;
        let session = process.session(cx)?;
        let out = data_asks::targets(process, cx, &what);
        allowed(process, cx, out.as_ref().map_or(&[], |out| &out.instructions))?;
        let out = out.map_err(CallError::Api)?;
        what.entries.iter().try_for_each(check_place)?;
        let (from, replace) = (store(&session), what.replace);
        let checked = move || {
            let paths: Vec<&str> = what.entries.iter().map(|entry| entry.path.0.as_str()).collect();
            let places = out.places(&paths)?;
            Taking::new(&from, &paths, places, replace)
        };
        let taking = blocking(&*session.tasks, super::TABLE_TASK, checked).await?.map_err(CallError::Api)?;
        let work = move |stop: &Stop, tell: &dyn Fn(Permille<u16>)| {
            taking.write(&mut |done| {
                tell(done);
                if stop.asked() {
                    ControlFlow::Break(())
                } else {
                    ControlFlow::Continue(())
                }
            })
        };
        start(&session, me.id, work)
    }

    /// Opens a file in the program the system has for it.
    pub(crate) type Opener = Arc<dyn Fn(&std::path::Path) -> std::io::Result<()> + Send + Sync>;

    pub(crate) async fn open_outside(process: &Process, cx: &CallContext, at: super::DataRefOwned) -> Reply<()> {
        if caller(&process.actors, cx)?.kind != sw_api_types::ActorKind::Person {
            return Err(Error::denied("only the person opens a file in another program".to_owned()).into());
        }
        check_place(&at)?;
        let session = process.session(cx)?;
        let opener = Arc::clone(&locked(&process.opener));
        let of = Arc::clone(&session);
        let open = move || {
            let copy = of.outside.make(&store(&of), at.path.0.as_str(), &std::env::temp_dir())?;
            opener(&copy).map_err(|_error| disk(DiskError::NotOpened))
        };
        blocking(&*session.tasks, super::TABLE_TASK, open).await?.map_err(CallError::Api)
    }

    /// Takes what let the caller of `cx` run this call, also where that goes no further.
    ///
    /// # Errors
    ///
    /// No person allowed one of the files `instructions`, which agents follow.
    fn allowed(process: &Process, cx: &CallContext, instructions: &[String]) -> Result<(), Error> {
        let key = BindingKey::of(cx, Access::Call, TAKING_OUT);
        let left = locked(&process.bindings).take_like(&key, &[], instructions);
        if instructions.is_empty() || left.is_some_and(|left| left.allows(instructions)) {
            return Ok(());
        }
        Err(Error::denied(NOT_ALLOWED.to_owned()))
    }

    /// Runs `work` as a job of `actor`; it hears whether to stop, and tells how far it is.
    fn start(
        session: &Arc<Session>,
        actor: sw_api_types::ActorId,
        work: impl FnOnce(&Stop, &dyn Fn(Permille<u16>)) -> Result<(), NotOut> + Send + 'static,
    ) -> Reply<JobId> {
        let Ok((job, stop)) = session.work.jobs().start(TAKING_OUT, actor, WRITING) else {
            let max = u32::try_from(JOBS_MAX).expect("JOBS_MAX fits a u32");
            return Err(CallError::Api(DataError::Limit { limit: LimitError::TooMany { max } }));
        };
        let task = Arc::clone(session);
        let run = Box::new(move || {
            let told = core::cell::Cell::new(Permille::new(0));
            let tell = |done: Permille<u16>| {
                if told.replace(done) != done {
                    task.work.jobs().progress(job, done, WRITING);
                    task.note(ChangeKind::Jobs);
                }
            };
            let written = work(&stop, &tell);
            let why = written.as_ref().err().map(ToString::to_string);
            task.work.jobs().end(
                job,
                match (&written, &why) {
                    (Err(NotOut::Stopped), _) => Ended::Cancelled,
                    (_, Some(why)) => Ended::Failed(why),
                    _ => Ended::Done,
                },
            );
            task.note(ChangeKind::Jobs);
        });
        if session.tasks.blocking(OUT_TASK, run).is_err() {
            session.work.jobs().end(job, Ended::Failed("no task started"));
            session.note(ChangeKind::Jobs);
            return Err(CallError::Api(disk(DiskError::Io)));
        }
        session.note(ChangeKind::Jobs);
        Ok(job)
    }

    /// Where the files of a call go.
    #[derive(Debug)]
    pub(crate) struct Goes {
        /// The file or the folder it names.
        pub(crate) to: PathBuf,
        /// The file of each entry within that folder.
        pub(crate) within: Vec<PathBuf>,
        /// Those of all these that agents follow as instructions, as the gate showed them; none for a person.
        pub(crate) instructions: Vec<String>,
    }

    impl Goes {
        /// The place of each of `entries`.
        fn places(self, entries: &[&str]) -> Result<Vec<PathBuf>, DataError> {
            let is_folder = entries.len() > 1 || self.to.is_dir();
            let named = sw_data::disk::places(entries, &self.to, is_folder)?;
            let places = if is_folder { self.within } else { named };
            let is_project = |file: &PathBuf| file.extension().is_some_and(|found| found.eq_ignore_ascii_case(crate::project::EXTENSION));
            if places.iter().any(|file| is_project(file) && file.exists()) {
                return Err(disk(DiskError::Refused));
            }
            Ok(places)
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) use out::Goes;
