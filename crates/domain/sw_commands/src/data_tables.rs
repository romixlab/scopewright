//! `data.create`, `append`, `finish`, `rows` and `cells`: tables and grids of the caller's project (DATA-4).
//!
//! What they do is [sw_data::tables]'s. Here is who calls, on which project, and a thread that may wait for the disk.

use crate::process::Process;
use crate::state::Session;
use std::sync::{Arc, Mutex};
use sw_actors::Connection;
use sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned, EntryRef, SessionTime};
use sw_capture::Actor;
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
use wire_weaver::call::{CallError, Error};
use ww_si::units::Item;
use ww_si::{Index, Nanos};

/// The name of the work on tables, run through [Tasks::blocking](sw_session_host::Tasks::blocking).
pub(crate) const TABLE_TASK: &str = "sw-data-table";

/// What a command on data answers.
type Reply<T> = Result<T, CallError<DataError>>;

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

    /// Ends early what connections fill that are not among `connected`: they went.
    fn keep(&self, session: &Session, connected: &[Connection]) {
        let Some(tables) = locked(&self.0).clone() else { return };
        let gone = tables.take_gone(|connection| connected.iter().any(|c| u64::from(c.0) == connection));
        if gone.is_empty() {
            return;
        }
        // each closes its run as it is dropped, which writes to the disk; without a thread it is closed here
        if session.tasks.blocking(TABLE_TASK, Box::new(move || drop(gone))).is_ok() {
            session.note(ChangeKind::Data);
        }
    }
}

/// Ends early the tables that connections which left were filling.
pub(crate) fn end_left(process: &Process, session: &Session) {
    session.filled.keep(session, &process.actors.connections());
}

/// The caller of `cx` as one that writes.
fn writer(process: &Process, cx: &CallContext) -> Reply<WriterId> {
    let connection = connection(cx);
    let me = process.actors.me(connection).map_err(|error| Error::denied(error.to_string()))?;
    Ok(WriterId { actor: me.id, connection: u64::from(connection.0) })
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

pub(crate) async fn create(process: &Process, cx: &CallContext, new: NewDatasetOwned) -> Reply<()> {
    let session = process.session(cx)?;
    let by = writer(process, cx)?;
    let me = process.actors.me(connection(cx)).map_err(|error| Error::denied(error.to_string()))?;
    let name = session.kept_name(me.id);
    let editor = Editor {
        actor: me.id,
        doer: Doer { name: &name, kind: me.kind },
        now: session.clock.now(),
    };
    let actor: Actor = session.change_tapes(|tapes| tapes.writes_as(editor));
    let maker = Maker { by: actor, record: sw_capture::run_record() };
    let path = new.path.clone();
    on_disk(&session, move |tables| tables.create(by, maker, &new)).await?;
    changed(&session, path.0.as_str());
    Ok(())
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
    let added = on_disk(&session, move |tables| tables.append(by, path.0.as_str(), at, &cells)).await?;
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

/// Refuses a place whose entries this version does not read.
pub(crate) fn check_place(at: &DataRefOwned) -> Result<(), DataError> {
    match at.place {
        DataPlaceOwned::Project => Ok(()),
        // TODO(DATA-8): read the tables of this PC and of the projects attached.
        DataPlaceOwned::Pc | DataPlaceOwned::Attached(_) | DataPlaceOwned::Unknown(_) => Err(DataError::Path { why: PathError::NoPlace }),
    }
}

pub(crate) async fn rows(process: &Process, cx: &CallContext, query: RowQueryOwned) -> Reply<RowPageOwned> {
    use eventfull_dataset::OpenDataset;
    check_place(&query.at).map_err(CallError::Api)?;
    let session = process.session(cx)?;
    let (store, placement) = {
        let tapes = session.tapes();
        (Arc::clone(tapes.captures().store()), tapes.captures().placement())
    };
    let read = move || {
        let OpenDataset::Table(table) = sw_data::tables::open(&store, query.at.path.0.as_str())? else {
            return Err(DataError::Table { why: TableError::OtherKind });
        };
        sw_data::rows::page(&*table, &query, &|clock, tick| {
            let shift = placement.shift(clock)?;
            Some(SessionTime::new(Nanos::new(tick.0.checked_add(shift.0)?)))
        })
    };
    blocking(&*session.tasks, TABLE_TASK, read).await?.map_err(CallError::Api)
}

pub(crate) async fn cells(process: &Process, cx: &CallContext, query: BoxQueryOwned) -> Reply<CellBoxOwned> {
    use eventfull_dataset::OpenDataset;
    check_place(&query.at).map_err(CallError::Api)?;
    let session = process.session(cx)?;
    let store = Arc::clone(session.tapes().captures().store());
    let read = move || match sw_data::tables::open(&store, query.at.path.0.as_str())? {
        // a grid that callers make has one quantity; of another the first is answered
        OpenDataset::Grid(quantities) => {
            let first = quantities.first().ok_or(DataError::Damaged)?;
            sw_data::boxes::answer(first, &query)
        }
        OpenDataset::Table(_) => Err(DataError::Table { why: TableError::OtherKind }),
    };
    blocking(&*session.tasks, TABLE_TASK, read).await?.map_err(CallError::Api)
}
