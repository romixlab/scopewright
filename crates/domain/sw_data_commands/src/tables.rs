//! `data.create`, `create_whole`, `append`, `finish`, `rows` and `cells`: tables and grids of the caller's project (DATA-4).
//!
//! What they do is [sw_data::tables]'s. Here is who calls, on which project, and a thread that may wait for the disk.

use crate::filled::{Reply, TABLE_TASK, changed, connected, writes_as};
use crate::host::{DataHost, DataSession};
use crate::leaves;
use crate::leaves::{CREATING, CREATING_WHOLE};
use crate::{files, places};
use eventfull_dataset::OpenDataset;
use std::sync::Arc;
use sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned, SessionTime};
use sw_calls::caller;
use sw_capture::eventfull_store::Store;
use sw_data::seen::Mark;
use sw_data::tables::{Maker, Tables, WriterId};
use sw_data_api::{
    Added, BoxQueryOwned, CellBoxOwned, DataError, NewCellsOwned, NewDatasetOwned, PathError, RowPageOwned, RowQueryOwned, TableError,
};
use sw_data_jobs::JobSession;
use sw_scripts::ScriptedSession;
use sw_session_api::ChangeKind;
use sw_session_host::calls::connection;
use sw_session_host::host::blocking;
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_si::units::Item;
use ww_si::{Index, Nanos};

/// Ends early the tables and gives up the files that connections which left were filling.
pub fn end_left(process: &impl DataHost, session: &impl DataSession) {
    session.filled().keep(session, connected(process));
    files::end_left(process, session);
}

/// The caller of `cx` as one that writes.
fn writer(process: &impl DataHost, cx: &CallContext) -> Reply<WriterId> {
    Ok(WriterId {
        actor: caller(process.actors(), cx)?.id,
        connection: u64::from(connection(cx).0),
    })
}

/// Runs `work` on the tables of `session` where it may wait for the disk.
async fn on_disk<T: Send + 'static>(
    session: &Arc<impl DataSession>,
    work: impl FnOnce(&Tables) -> Result<T, DataError> + Send + 'static,
) -> Reply<T> {
    let tables = session.filled().of(&**session);
    blocking(&**session.tasks(), TABLE_TASK, move || work(&tables)).await?.map_err(CallError::Api)
}

/// The caller of `cx` as the maker of a new entry of `session`.
fn maker(process: &impl DataHost, cx: &CallContext, session: &impl DataSession) -> Reply<Maker> {
    let me = caller(process.actors(), cx)?;
    let actor = writes_as(session, me.id, me.kind);
    Ok(Maker { by: actor, record: sw_capture::run_record() })
}

/// What `new` of the command at `command` replaces, as the caller was let to; `None` where it replaces nothing.
async fn replaced(
    process: &impl DataHost,
    cx: &CallContext,
    session: &impl DataSession,
    (command, new): (&str, &NewDatasetOwned),
) -> Reply<Option<Mark>> {
    if new.replace {
        leaves::held(process, cx, session, (command, new.path.0.as_str())).await
    } else {
        Ok(None)
    }
}

pub(crate) async fn create(process: &impl DataHost, cx: &CallContext, new: NewDatasetOwned) -> Reply<()> {
    let session = process.session_of(cx)?;
    let by = writer(process, cx)?;
    let maker = maker(process, cx, &*session)?;
    let path = new.path.clone();
    let seen = replaced(process, cx, &*session, (CREATING, &new)).await?;
    on_disk(&session, move |tables| tables.create(by, maker, &new, seen)).await?;
    changed(&*session, path.0.as_str());
    // the caller may have gone before the table was there
    end_left(process, &*session);
    Ok(())
}

pub(crate) async fn create_whole(process: &impl DataHost, cx: &CallContext, new: NewDatasetOwned, cells: NewCellsOwned) -> Reply<()> {
    let session = process.session_of(cx)?;
    let by = writer(process, cx)?;
    let maker = maker(process, cx, &*session)?;
    let seen = replaced(process, cx, &*session, (CREATING_WHOLE, &new)).await?;
    let keep = locked(process.settings()).settings_of(session.id()).data.keep_free;
    let of = Arc::clone(&session);
    on_disk(&session, move |tables| {
        sw_data::disk::room(of.free(), keep, sw_data::tables::size(&cells))?;
        tables.create_whole(by, maker, &new, &cells, seen)?;
        // told here: the table is there though its caller may have gone
        changed(&*of, new.path.0.as_str());
        Ok(())
    })
    .await
}

pub(crate) async fn append(
    process: &impl DataHost,
    cx: &CallContext,
    path: DataPathOwned,
    at: Option<Index<Item, u64>>,
    cells: NewCellsOwned,
) -> Reply<Added> {
    let session = process.session_of(cx)?;
    let by = writer(process, cx)?;
    let keep = locked(process.settings()).settings_of(session.id()).data.keep_free;
    let of = Arc::clone(&session);
    let added = on_disk(&session, move |tables| {
        sw_data::disk::room(of.free(), keep, sw_data::tables::size(&cells))?;
        tables.append(by, path.0.as_str(), at, &cells)
    })
    .await?;
    session.tell(ChangeKind::Data);
    Ok(added)
}

pub(crate) async fn finish(process: &impl DataHost, cx: &CallContext, path: DataPathOwned) -> Reply<()> {
    let session = process.session_of(cx)?;
    let by = writer(process, cx)?;
    let at = path.clone();
    on_disk(&session, move |tables| tables.finish(by, at.0.as_str())).await?;
    changed(&*session, path.0.as_str());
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

pub(crate) async fn rows(process: &impl DataHost, cx: &CallContext, query: RowQueryOwned) -> Reply<RowPageOwned> {
    if query.at.place != DataPlaceOwned::Project {
        return places::rows(process, cx, query).await;
    }
    let session = process.session_of(cx)?;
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
    blocking(&**session.tasks(), TABLE_TASK, read).await?.map_err(CallError::Api)
}

pub(crate) async fn cells(process: &impl DataHost, cx: &CallContext, query: BoxQueryOwned) -> Reply<CellBoxOwned> {
    if query.at.place != DataPlaceOwned::Project {
        return places::cells(process, cx, query).await;
    }
    let session = process.session_of(cx)?;
    let store = Arc::clone(session.tapes().captures().store());
    let read = move || cells_at(&store, query.at.path.0.as_str(), &query);
    blocking(&**session.tasks(), TABLE_TASK, read).await?.map_err(CallError::Api)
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
