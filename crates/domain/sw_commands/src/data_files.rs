//! `data.read_file`, `put_file`, `set`, `remove` and `take_out`: the files of the caller's project, and what is done to an
//! entry of any kind (DATA-2).
//!
//! What they do is [sw_data::files]', [sw_data::edit]'s and [sw_data::disk]'s. Here is who calls, on which project, where the
//! files go, and a thread that may wait for the disk.

use crate::actors::caller;
use crate::data_asks::REMOVING;
use crate::data_places;
use crate::data_shown::{self, SETTING};
use crate::data_tables::{Reply, TABLE_TASK, changed, connected, free, writes_as};
use crate::process::Process;
use crate::state::Session;
use std::sync::Arc;
use sw_api_types::{ActorId, ActorKind, DataPathOwned, DataPlaceOwned, DataRefOwned, EntryRef};
use sw_capture::eventfull_store::Store;
use sw_data::files::Room;
use sw_data::seen::{Lying, Mark};
use sw_data_api::{DataError, EntryChangeOwned, FilePartOwned, NewPartOwned, PartWanted, PathError};
use sw_session_api::ChangeKind;
use sw_session_host::calls::wrong_state;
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
    if at.place != DataPlaceOwned::Project {
        return data_places::read(process, cx, at, wanted).await;
    }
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
    let giver = data_shown::giver(cx, &me);
    let leave = data_shown::put_leave(process, cx, &session, &part).await?;
    let work = move || {
        let room = Room { free: free(&of), keep };
        of.moving.puts(&store(&of)).take(giver, by, &part, room, leave)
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

/// Counts `made` as an unsaved change of `session`, tells who follows the project, and has its settings and its scripts in use
/// as they are now.
pub(crate) async fn edited(process: &Process, session: &Arc<Session>, made: EntryRef) {
    if let EntryRef::Project(entry) = made {
        session.change_tapes(|tapes| tapes.note_unsaved(entry));
    }
    session.note(ChangeKind::Data);
    follow(process, session, made).await;
}

/// Has the settings and the scripts of `session` in use as they are after the entry `made`.
pub(crate) async fn follow(process: &Process, session: &Arc<Session>, made: EntryRef) {
    crate::data_settings::follow(process, session);
    let by = store(session).project().actor_of(made);
    sw_scripts::project_changed(process, session, by.unwrap_or(ActorId(0))).await;
}

/// Refuses to take a script away that runs, at one of `paths` or in a folder of that name.
fn check_none_runs(process: &Process, session: &Session, paths: &[DataPathOwned]) -> Reply<()> {
    if paths.iter().any(|path| process.scripts.runs_below(session.id, path.0.as_str())) {
        return Err(wrong_state("a script there runs: stop it first"));
    }
    Ok(())
}

pub(crate) async fn set(process: &Process, cx: &CallContext, path: DataPathOwned, change: EntryChangeOwned) -> Reply<()> {
    let session = process.session(cx)?;
    let me = caller(&process.actors, cx)?;
    let by = writes_as(&session, me.id, me.kind);
    let seen = data_shown::held(process, cx, &session, (SETTING, path.0.as_str())).await?;
    let store = store(&session);
    let work = move || sw_data::edit::set(&store, by, (path.0.as_str(), seen), &change);
    let made = blocking(&*session.tasks, TABLE_TASK, work).await?.map_err(CallError::Api)?;
    if let Some(made) = made {
        edited(process, &session, made).await;
    }
    Ok(())
}

pub(crate) async fn remove(process: &Process, cx: &CallContext, paths: Vec<DataPathOwned>) -> Reply<()> {
    let session = process.session(cx)?;
    check_none_runs(process, &session, &paths)?;
    let me = caller(&process.actors, cx)?;
    let by = writes_as(&session, me.id, me.kind);
    let store = store(&session);
    let seen = if me.kind == ActorKind::Person {
        None
    } else {
        Some(as_shown(process, cx, &session, paths.clone()).await?)
    };
    let work = move || sw_data::edit::remove(&store, by, paths.iter().map(|path| path.0.as_str()), seen);
    let made = blocking(&*session.tasks, TABLE_TASK, work).await?.map_err(CallError::Api)?;
    if let Some(made) = made {
        edited(process, &session, made).await;
    }
    Ok(())
}

/// What lies at `paths`, which the caller of `cx`, who is no person, removes; refused where it is not what the person said yes
/// to.
async fn as_shown(process: &Process, cx: &CallContext, session: &Session, paths: Vec<DataPathOwned>) -> Reply<Mark> {
    let store = store(session);
    let look = move || Lying::at(&store, &paths.iter().map(|path| path.0.as_str()).collect::<Vec<_>>());
    let seen = blocking(&*session.tasks, TABLE_TASK, look).await?.mark;
    if data_shown::leave_of(process, cx, REMOVING, (Some(&seen), &[])).is_none() {
        return Err(CallError::Api(DataError::Path { why: PathError::Changed }));
    }
    Ok(seen)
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
pub(crate) use out::{Drives, Opener, Unfinished, open_outside, start, take_out};

#[cfg(not(target_arch = "wasm32"))]
mod out {
    use super::{Reply, caller, store};
    use crate::data_asks::{self, TAKING_OUT};
    use crate::data_shown;
    use crate::gate::Binding;
    use crate::process::Process;
    use crate::state::Session;
    use core::ops::ControlFlow;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use sw_api_types::{ActorKind, DataPlaceOwned, DataRefOwned, LimitError, OutcomeOwned, REASON_MAX};
    use sw_capture::eventfull_store::Store;
    use sw_data::disk::{NotOut, Taking};
    use sw_data::seen::Mark;
    use sw_data_api::{DataError, DiskError, PathError, TakeOutOwned};
    use sw_jobs::{Ended, Stop};
    use sw_session_api::{ChangeKind, JOBS_MAX, JobId};
    use sw_session_host::host::blocking;
    use sw_session_host::lock::locked;
    use wire_weaver::CallContext;
    use wire_weaver::call::{CallError, Error};
    use ww_api::prelude::MaxLen;
    use ww_si::{Bytes, Permille};

    /// What the job says it does.
    const WRITING: &str = "writing the files";

    /// The name of the job's thread, run through [Tasks::blocking](sw_session_host::Tasks::blocking).
    const OUT_TASK: &str = "sw-data-out";

    /// Why a call ends whose instruction files no person allowed.
    const NOT_ALLOWED: &str = "a person must allow a file that agents follow as instructions";

    fn disk(why: DiskError) -> DataError {
        DataError::Disk { why }
    }

    /// Refuses another place than the project, for a command that works in the project alone.
    fn check_place(at: &DataRefOwned) -> Reply<()> {
        if at.place == DataPlaceOwned::Project {
            Ok(())
        } else {
            Err(CallError::Api(DataError::Path { why: PathError::NoPlace }))
        }
    }

    pub(crate) async fn take_out(process: &Process, cx: &CallContext, what: TakeOutOwned) -> Reply<JobId> {
        let me = caller(&process.actors, cx)?;
        let session = process.session(cx)?;
        let entries: Vec<&str> = what.entries.iter().map(|entry| entry.path.0.as_str()).collect();
        let out = data_asks::targets(process, cx, (what.to.0.as_str(), &entries)).map_err(CallError::Api)?;
        what.entries.iter().try_for_each(check_place)?;
        let instructions = out.instructions.clone();
        let (taking, mark) = checked(process, &session, me.kind, (out, &what)).await?;
        let left = let_run(process, cx, (mark.as_ref(), &instructions), &what)?;
        let work = move |stop: &Stop, tell: &dyn Fn(Permille<u16>)| {
            taking
                .write(&mut |done| {
                    tell(done);
                    if stop.asked() {
                        ControlFlow::Break(())
                    } else {
                        ControlFlow::Continue(())
                    }
                })
                .map_err(|not| match not {
                    NotOut::Stopped => Unfinished::Stopped,
                    not => Unfinished::Failed(not.to_string()),
                })
        };
        start(&session, (TAKING_OUT, WRITING), (me.id, left), work)
    }

    /// The files of `what` with the places `out` gives them, on a drive with room; for a caller who is no person with the mark of
    /// what is written.
    async fn checked(
        process: &Process,
        session: &Arc<Session>,
        kind: ActorKind,
        (out, what): (Goes, &TakeOutOwned),
    ) -> Reply<(Taking, Option<Mark>)> {
        let is_person = kind == ActorKind::Person;
        // a person's drive may be smaller than what stays free of the project's
        let keep = if is_person {
            Bytes::new(0)
        } else {
            locked(&process.settings).settings_of(session.id).data.keep_free
        };
        let drives = Arc::clone(&locked(&process.drives));
        let (from, what) = (store(session), what.clone());
        let look = move || {
            let paths: Vec<&str> = what.entries.iter().map(|entry| entry.path.0.as_str()).collect();
            let places = out.places(&paths)?;
            let taking = taking(&from, (&paths, places), what.replace)?;
            let free = taking.folder().and_then(|folder| drives(folder).ok());
            sw_data::disk::room(free.map(Bytes::new), keep, taking.size())?;
            let mark = taking.mark(&paths);
            Ok(if is_person { (taking, None) } else { (taking.fixed(), Some(mark)) })
        };
        blocking(&*session.tasks, super::TABLE_TASK, look).await?.map_err(CallError::Api)
    }

    /// The files at `entries` of `from`, for their `places` with what lies there now. Never over a project: one that comes there
    /// later stays too, as nothing is written over that was not there now.
    pub(crate) fn taking(from: &Arc<Store>, (entries, places): (&[&str], Vec<PathBuf>), replace: bool) -> Result<Taking, DataError> {
        let taking = Taking::new(from, entries, places, replace)?;
        let is_project = |file: &Path| file.extension().is_some_and(|found| found.eq_ignore_ascii_case(crate::project::EXTENSION));
        if taking.goes_over(is_project) {
            return Err(disk(DiskError::Refused));
        }
        Ok(taking)
    }

    /// What let the caller of `cx` write `what` with this mark, `None` for a person's, and these files of instructions. Refused
    /// where the gate let another state be written.
    fn let_run(
        process: &Process,
        cx: &CallContext,
        (mark, files): (Option<&Mark>, &[String]),
        what: &TakeOutOwned,
    ) -> Reply<Option<Binding>> {
        let mut left = data_shown::leave_of(process, cx, TAKING_OUT, (mark, files));
        if mark.is_some() && left.is_none() {
            return Err(CallError::Api(DataError::Path { why: PathError::Changed }));
        }
        if !files.is_empty() && !left.as_ref().is_some_and(|left| left.allows(files)) {
            return Err(Error::denied(NOT_ALLOWED.to_owned()).into());
        }
        if let Some(left) = &mut left {
            // first where it goes, as an act keeps the start alone
            left.args = serde_json::json!({ "to": what.to.0.as_str(), "entries": what.entries.len() }).to_string();
        }
        Ok(left)
    }

    /// Tells the bytes free on the drive of a folder.
    pub(crate) type Drives = Arc<dyn Fn(&std::path::Path) -> std::io::Result<u64> + Send + Sync>;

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

    /// Why a job did not do all it was to do.
    #[derive(Debug)]
    pub(crate) enum Unfinished {
        /// It was stopped.
        Stopped,
        /// It failed, for this reason.
        Failed(String),
    }

    /// Runs `work` as a job of `actor` for the call of `command`, which says it does `phase`; it hears whether to stop, and tells
    /// how far it is. As it ends, an act says so where it was `left` to run: no undo takes back what was written.
    pub(crate) fn start(
        session: &Arc<Session>,
        (command, phase): (&'static str, &'static str),
        (actor, left): (sw_api_types::ActorId, Option<Binding>),
        work: impl FnOnce(&Stop, &dyn Fn(Permille<u16>)) -> Result<(), Unfinished> + Send + 'static,
    ) -> Reply<JobId> {
        let Ok((job, stop)) = session.work.jobs().start(command, actor, phase) else {
            let max = u32::try_from(JOBS_MAX).expect("JOBS_MAX fits a u32");
            return Err(CallError::Api(DataError::Limit { limit: LimitError::TooMany { max } }));
        };
        let task = Arc::clone(session);
        let run = Box::new(move || {
            let told = core::cell::Cell::new(Permille::new(0));
            let tell = |done: Permille<u16>| {
                if told.replace(done) != done {
                    task.work.jobs().progress(job, done, phase);
                    task.note(ChangeKind::Jobs);
                }
            };
            let written = work(&stop, &tell);
            if let Some(left) = left {
                let outcome = match &written {
                    Err(Unfinished::Stopped) => OutcomeOwned::Cancelled,
                    Err(Unfinished::Failed(why)) => OutcomeOwned::Failed {
                        error: MaxLen::new(sw_actors::clipped(why, REASON_MAX)).expect("clipped to REASON_MAX"),
                    },
                    Ok(()) => OutcomeOwned::Ok,
                };
                task.record(left.act(None, command, task.clock.now(), outcome));
            }
            task.work.jobs().end(
                job,
                match &written {
                    Err(Unfinished::Stopped) => Ended::Cancelled,
                    Err(Unfinished::Failed(why)) => Ended::Failed(why),
                    Ok(()) => Ended::Done,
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
        pub(crate) fn places(self, entries: &[&str]) -> Result<Vec<PathBuf>, DataError> {
            let is_folder = entries.len() > 1 || self.to.is_dir();
            if is_folder && self.to.is_file() {
                return Err(disk(DiskError::Exists));
            }
            let named = sw_data::disk::places(entries, &self.to, is_folder)?;
            Ok(if is_folder { self.within } else { named })
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) use out::{Goes, taking};
