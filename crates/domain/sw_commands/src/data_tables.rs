//! `data.create`, `create_whole`, `append`, `finish`, `rows` and `cells`: tables and grids of the caller's project (DATA-4).
//!
//! What they do is [sw_data::tables]'s. Here is who calls, on which project, and a thread that may wait for the disk.

use crate::actors::caller;
use crate::data_shown::{self, CREATING, CREATING_WHOLE};
use crate::process::Process;
use crate::state::Session;
use crate::{data_files, data_places};
use eventfull_dataset::OpenDataset;
use std::sync::{Arc, Mutex};
use sw_api_types::{ActorId, ActorKind, DataPathOwned, DataPlaceOwned, DataRefOwned, EntryRef, SessionTime};
use sw_capture::Actor;
use sw_capture::eventfull_store::Store;
use sw_data::seen::Mark;
use sw_data::tables::{Maker, Tables, WriterId};
use sw_data_api::{
    Added, BoxQueryOwned, CellBoxOwned, DataError, NewCellsOwned, NewDatasetOwned, PathError, RowPageOwned, RowQueryOwned, TableError,
};
use sw_session::{Doer, Editor};
use sw_session_api::ChangeKind;
use sw_session_host::calls::connection;
use sw_session_host::host::blocking;
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_si::units::Item;
use ww_si::{Bytes, Index, Nanos};

/// The name of the work on tables, run through [Tasks::blocking](sw_session_host::Tasks::blocking).
pub(crate) const TABLE_TASK: &str = "sw-data-table";

/// What a command on data answers.
pub(crate) type Reply<T> = Result<T, CallError<DataError>>;

/// The tables that callers fill in the project of a session.
#[derive(Default)]
pub(crate) struct Filled(Mutex<Option<Arc<Tables>>>);

impl Filled {
    /// Those of the store that `session` has now. Those of a store it had before end early.
    fn of(&self, session: &Session) -> Arc<Tables> {
        let (store, clock) = {
            let tapes = session.tapes();
            let captures = tapes.captures();
            (Arc::clone(captures.store()), captures.session().key())
        };
        let mut held = locked(&self.0);
        match held.as_ref().filter(|tables| tables.is_of(&store)) {
            Some(tables) => Arc::clone(tables),
            None => Arc::clone(held.insert(Arc::new(Tables::new(&store, clock)))),
        }
    }

    /// Ends early what connections fill that are not `connected` any more.
    fn keep(&self, session: &Session, connected: impl Fn(u64) -> bool) {
        let Some(tables) = locked(&self.0).clone() else { return };
        let gone = tables.take_gone(connected);
        if gone.is_empty() {
            return;
        }
        // each closes its run as it is dropped, which writes to the disk; without a thread it is closed here
        if session.tasks.blocking(TABLE_TASK, Box::new(move || drop(gone))).is_ok() {
            session.note(ChangeKind::Data);
        }
    }
}

/// Whether a connection, by its number, is still there.
pub(crate) fn connected(process: &Process) -> impl Fn(u64) -> bool + use<> {
    let connected = process.actors.connections();
    move |connection| connected.iter().any(|c| u64::from(c.0) == connection)
}

/// Ends early the tables and gives up the files that connections which left were filling.
pub(crate) fn end_left(process: &Process, session: &Session) {
    session.filled.keep(session, connected(process));
    data_files::end_left(process, session);
}

/// Ends early every table that is filled in the project of `session`, which is copied to another file: a copy holds no
/// table that somebody writes. Their rows stay.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn end_all(session: &Session) {
    let tables = locked(&session.filled.0).clone();
    drop(tables.map(|tables| tables.take_gone(|_connection| false)));
}

/// The caller of `cx` as one that writes.
fn writer(process: &Process, cx: &CallContext) -> Reply<WriterId> {
    Ok(WriterId {
        actor: caller(&process.actors, cx)?.id,
        connection: u64::from(connection(cx).0),
    })
}

/// `actor`, which is a `kind`, as the project of `session` names who writes.
pub(crate) fn writes_as(session: &Session, actor: ActorId, kind: ActorKind) -> Actor {
    let name = session.kept_name(actor);
    let editor = Editor {
        actor,
        doer: Doer { name: &name, kind },
        now: session.clock.now(),
    };
    session.change_tapes(|tapes| tapes.writes_as(editor))
}

/// The bytes free on the disk that `session` writes to, where it writes to one that says so.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn free(session: &Session) -> Option<Bytes<u64>> {
    crate::disk::free(session)
}

/// A browser keeps everything in memory.
#[cfg(target_arch = "wasm32")]
pub(crate) fn free(_session: &Session) -> Option<Bytes<u64>> {
    None
}

/// Runs `work` on the tables of `session` where it may wait for the disk.
async fn on_disk<T: Send + 'static>(
    session: &Arc<Session>,
    work: impl FnOnce(&Tables) -> Result<T, DataError> + Send + 'static,
) -> Reply<T> {
    let tables = session.filled.of(session);
    blocking(&*session.tasks, TABLE_TASK, move || work(&tables)).await?.map_err(CallError::Api)
}

/// Counts what lies at `path` as an unsaved change, and tells who follows the project.
pub(crate) fn changed(session: &Session, path: &str) {
    session.change_tapes(|tapes| {
        let made = tapes.captures().store().path_versions(path).pop();
        if let Some(EntryRef::Project(entry)) = made.map(|version| version.by.at) {
            tapes.note_unsaved(entry);
        }
    });
    session.note(ChangeKind::Data);
}

/// The caller of `cx` as the maker of a new entry of `session`.
fn maker(process: &Process, cx: &CallContext, session: &Session) -> Reply<Maker> {
    let me = caller(&process.actors, cx)?;
    let actor = writes_as(session, me.id, me.kind);
    Ok(Maker { by: actor, record: sw_capture::run_record() })
}

/// What `new` of the command at `command` replaces, as the caller was let to; `None` where it replaces nothing.
async fn replaced(process: &Process, cx: &CallContext, session: &Session, (command, new): (&str, &NewDatasetOwned)) -> Reply<Option<Mark>> {
    if new.replace {
        data_shown::held(process, cx, session, (command, new.path.0.as_str())).await
    } else {
        Ok(None)
    }
}

pub(crate) async fn create(process: &Process, cx: &CallContext, new: NewDatasetOwned) -> Reply<()> {
    let session = process.session(cx)?;
    let by = writer(process, cx)?;
    let maker = maker(process, cx, &session)?;
    let path = new.path.clone();
    let seen = replaced(process, cx, &session, (CREATING, &new)).await?;
    on_disk(&session, move |tables| tables.create(by, maker, &new, seen)).await?;
    changed(&session, path.0.as_str());
    // the caller may have gone before the table was there
    end_left(process, &session);
    Ok(())
}

pub(crate) async fn create_whole(process: &Process, cx: &CallContext, new: NewDatasetOwned, cells: NewCellsOwned) -> Reply<()> {
    let session = process.session(cx)?;
    let by = writer(process, cx)?;
    let maker = maker(process, cx, &session)?;
    let seen = replaced(process, cx, &session, (CREATING_WHOLE, &new)).await?;
    let keep = locked(&process.settings).settings_of(session.id).data.keep_free;
    let of = Arc::clone(&session);
    on_disk(&session, move |tables| {
        sw_data::disk::room(free(&of), keep, sw_data::tables::size(&cells))?;
        tables.create_whole(by, maker, &new, &cells, seen)?;
        // told here: the table is there though its caller may have gone
        changed(&of, new.path.0.as_str());
        Ok(())
    })
    .await
}

pub(crate) async fn append(
    process: &Process,
    cx: &CallContext,
    path: DataPathOwned,
    at: Option<Index<Item, u64>>,
    cells: NewCellsOwned,
) -> Reply<Added> {
    let session = process.session(cx)?;
    let by = writer(process, cx)?;
    let keep = locked(&process.settings).settings_of(session.id).data.keep_free;
    let of = Arc::clone(&session);
    let added = on_disk(&session, move |tables| {
        sw_data::disk::room(free(&of), keep, sw_data::tables::size(&cells))?;
        tables.append(by, path.0.as_str(), at, &cells)
    })
    .await?;
    session.note(ChangeKind::Data);
    Ok(added)
}

pub(crate) async fn finish(process: &Process, cx: &CallContext, path: DataPathOwned) -> Reply<()> {
    let session = process.session(cx)?;
    let by = writer(process, cx)?;
    let at = path.clone();
    on_disk(&session, move |tables| tables.finish(by, at.0.as_str())).await?;
    changed(&session, path.0.as_str());
    Ok(())
}

/// Refuses another place than the project, for a command that works in the project alone and has its own errors.
pub(crate) fn in_project(at: &DataRefOwned) -> Result<(), DataError> {
    if at.place == DataPlaceOwned::Project {
        Ok(())
    } else {
        Err(DataError::Path { why: PathError::NoPlace })
    }
}

pub(crate) async fn rows(process: &Process, cx: &CallContext, query: RowQueryOwned) -> Reply<RowPageOwned> {
    if query.at.place != DataPlaceOwned::Project {
        return data_places::rows(process, cx, query).await;
    }
    let session = process.session(cx)?;
    let (store, placement) = {
        let tapes = session.tapes();
        (Arc::clone(tapes.captures().store()), tapes.captures().placement())
    };
    let read = move || {
        rows_at(&store, query.at.path.0.as_str(), &query, &|clock, tick| {
            let shift = placement.shift(clock)?;
            Some(SessionTime::new(Nanos::new(tick.0.checked_add(shift.0)?)))
        })
    };
    blocking(&*session.tasks, TABLE_TASK, read).await?.map_err(CallError::Api)
}

pub(crate) async fn cells(process: &Process, cx: &CallContext, query: BoxQueryOwned) -> Reply<CellBoxOwned> {
    if query.at.place != DataPlaceOwned::Project {
        return data_places::cells(process, cx, query).await;
    }
    let session = process.session(cx)?;
    let store = Arc::clone(session.tapes().captures().store());
    let read = move || cells_at(&store, query.at.path.0.as_str(), &query);
    blocking(&*session.tasks, TABLE_TASK, read).await?.map_err(CallError::Api)
}

/// The rows of the table at `at` of `store` that `query` asks for.
pub(crate) fn rows_at(
    store: &Arc<Store>,
    at: &str,
    query: &RowQueryOwned,
    time: sw_data::rows::TimeOf<'_>,
) -> Result<RowPageOwned, DataError> {
    match sw_data::tables::open(store, at)? {
        OpenDataset::Table(table) => sw_data::rows::page(&*table, query, time),
        OpenDataset::Grid(_) => Err(DataError::Table { why: TableError::OtherKind }),
    }
}

/// The cells of the grid at `at` of `store` that `query` asks for.
pub(crate) fn cells_at(store: &Arc<Store>, at: &str, query: &BoxQueryOwned) -> Result<CellBoxOwned, DataError> {
    match sw_data::tables::open(store, at)? {
        // a grid that callers make has one quantity; of another the first is answered
        OpenDataset::Grid(quantities) => sw_data::boxes::answer(quantities.first().ok_or(DataError::Damaged)?, query),
        OpenDataset::Table(_) => Err(DataError::Table { why: TableError::OtherKind }),
    }
}
