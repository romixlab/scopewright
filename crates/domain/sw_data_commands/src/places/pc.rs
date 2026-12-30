//! The places of this PC, and what is read there.

use super::project;
use crate::host::DataHost;
use crate::host::DataSession;
use crate::tables::{Reply, TABLE_TASK, cells_at, rows_at};
use std::path::PathBuf;
use std::sync::Arc;
use sw_actors::Access;
use sw_api_types::{ActorKind, DataPathOwned, DataPlaceOwned, DataRefOwned, SessionTime};
use sw_calls::caller;
use sw_data::files::Elsewhere;
use sw_data_api::{
    BoxQueryOwned, CellBoxOwned, DataError, DiskError, EntryDetailOwned, EntryPageOwned, EntryQueryOwned, FilePartOwned, NewPlaceOwned,
    PLACES_MAX, PartWanted, PathError, PlaceInfoOwned, RowPageOwned, RowQueryOwned, TableError,
};
use sw_data_jobs::JobSession;
use sw_places::{Found, Places};
use sw_session_api::ChangeKind;
use sw_session_host::host::blocking;
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::units::Item;
use ww_si::{Index, Nanos};

/// The places of this PC; `None` for sessions in memory, which have no folder.
fn of(process: &impl DataHost) -> Option<Arc<Places>> {
    let library = process.folders().map(|folders| folders.root().join("library"))?;
    let mut places = locked(&process.desk().places);
    Some(Arc::clone(places.get_or_insert_with(|| Arc::new(Places::new(library)))))
}

/// [of], or why there are none.
pub(crate) fn needed(process: &impl DataHost) -> Result<Arc<Places>, Error> {
    of(process).ok_or_else(|| Error::unavailable(sw_session_host::calls::NO_FILES))
}

/// The entry `at`, for the app itself to show. It waits for the disk.
///
/// # Errors
///
/// [PathError::NoPlace], also where the sessions keep no files, and why it does not read.
pub fn elsewhere(process: &impl DataHost, at: &DataRefOwned) -> Result<Elsewhere, DataError> {
    let places = of(process).ok_or(DataError::Path { why: PathError::NoPlace })?;
    Ok(match places.find(at)? {
        Found::Stored { project, path } => Elsewhere::Stored {
            store: Arc::clone(&project.store),
            path: path.0.as_str().to_owned(),
        },
        Found::OnDisk(file) => Elsewhere::File(Arc::new(file)),
        Found::Script { text, .. } => Elsewhere::File(Arc::new(text)),
    })
}

/// Runs `work` on the places where it may wait for the disk.
async fn on_disk<T: Send + 'static>(
    process: &impl DataHost,
    cx: &CallContext,
    work: impl FnOnce(&Places) -> Result<T, DataError> + Send + 'static,
) -> Reply<T> {
    let (places, session) = (needed(process)?, process.session_of(cx)?);
    blocking(&**session.tasks(), TABLE_TASK, move || work(&places)).await?.map_err(CallError::Api)
}

pub async fn list(
    process: &impl DataHost,
    cx: &CallContext,
    query: EntryQueryOwned,
    after: Option<DataPathOwned>,
) -> Reply<EntryPageOwned> {
    if query.place == DataPlaceOwned::Pc && of(process).is_none() {
        return Ok(sw_entries::nothing());
    }
    on_disk(process, cx, move |places| places.page(&query, after.as_ref())).await
}

pub(crate) async fn describe(
    process: &impl DataHost,
    cx: &CallContext,
    at: DataRefOwned,
    from: Option<Index<Item, u32>>,
) -> Reply<EntryDetailOwned> {
    on_disk(process, cx, move |places| places.describe(&at, from)).await
}

pub(crate) async fn rows(process: &impl DataHost, cx: &CallContext, query: RowQueryOwned) -> Reply<RowPageOwned> {
    let read = move |places: &Places| {
        let Found::Stored { project, path } = places.find(&query.at)? else {
            return Err(DataError::Table { why: TableError::OtherKind });
        };
        // the time of another project leads nowhere here: it is told as its clock tells it
        rows_at(&project.store, path.0.as_str(), &query, &|_clock, tick| Some(SessionTime::new(Nanos::new(tick.0))))
    };
    on_disk(process, cx, read).await
}

pub(crate) async fn cells(process: &impl DataHost, cx: &CallContext, query: BoxQueryOwned) -> Reply<CellBoxOwned> {
    let read = move |places: &Places| {
        let Found::Stored { project, path } = places.find(&query.at)? else {
            return Err(DataError::Table { why: TableError::OtherKind });
        };
        cells_at(&project.store, path.0.as_str(), &query)
    };
    on_disk(process, cx, read).await
}

pub(crate) async fn read(process: &impl DataHost, cx: &CallContext, at: DataRefOwned, wanted: PartWanted) -> Reply<FilePartOwned> {
    let reads = process.session_of(cx)?.moving().reads();
    let part = move |places: &Places| {
        let found = places.find(&at)?;
        match (&found, found.source()) {
            (_, Some(source)) => reads.part_of(source, &at, wanted),
            (Found::Stored { project, path }, None) => {
                let within = DataRefOwned { path: path.clone(), ..at };
                reads.part(&project.store, &within, wanted)
            }
            _ => Err(DataError::Path { why: PathError::WrongRoot }),
        }
    };
    on_disk(process, cx, part).await
}

pub(crate) async fn places(process: &impl DataHost, cx: &CallContext) -> Reply<MaxLen<Vec<PlaceInfoOwned>, PLACES_MAX>> {
    let is_person = caller(process.actors(), cx)?.kind == ActorKind::Person;
    if of(process).is_none() {
        return Ok(MaxLen::new(vec![project()]).expect("one place"));
    }
    let list = move |places: &Places| {
        let mut all = places.list()?.into_inner();
        if !is_person {
            // where a person keeps what is no matter of an agent's: it names a place
            all.iter_mut().for_each(|place| place.path = None);
        }
        Ok(MaxLen::new(all).expect("as many as before"))
    };
    on_disk(process, cx, list).await
}

pub(crate) async fn attach(process: &impl DataHost, cx: &CallContext, place: NewPlaceOwned) -> Reply<()> {
    let at = named(process, cx, place.path.0.as_str())?;
    on_disk(process, cx, move |places| places.attach(&place.name, &at)).await?;
    // the places are those of every session
    process.tell_all(ChangeKind::Data);
    Ok(())
}

pub(crate) async fn detach(process: &impl DataHost, cx: &CallContext, name: String) -> Reply<()> {
    on_disk(process, cx, move |places| places.detach(&name)).await?;
    process.tell_all(ChangeKind::Data);
    Ok(())
}

pub(crate) async fn rename_on_pc(process: &impl DataHost, cx: &CallContext, path: DataPathOwned, to: DataPathOwned) -> Reply<()> {
    on_disk(process, cx, move |places| places.rename(path.0.as_str(), to.0.as_str())).await?;
    process.tell_all(ChangeKind::Data);
    Ok(())
}

pub(crate) async fn remove_on_pc(process: &impl DataHost, cx: &CallContext, paths: Vec<DataPathOwned>) -> Reply<()> {
    let remove = move |places: &Places| {
        let paths: Vec<_> = paths.iter().map(|path| path.0.as_str()).collect();
        places.remove(&paths)
    };
    let removed = on_disk(process, cx, remove).await;
    // also where the disk refused one: those before it are gone
    process.tell_all(ChangeKind::Data);
    removed
}

/// The folder or the file at `path` for the caller of `cx`: a person's as given, another's as its reach allows a read. What is
/// closed to every agent is attached by nobody, as each agent reads what is attached.
fn named(process: &impl DataHost, cx: &CallContext, path: &str) -> Reply<PathBuf> {
    let refused = || CallError::Api(DataError::Disk { why: DiskError::Refused });
    let folders = process.folders().ok_or_else(|| Error::unavailable(sw_session_host::calls::NO_FILES))?;
    let kind = caller(process.actors(), cx)?.kind;
    let reach = process.actors().reach();
    let file = sw_actors::confine(kind, (reach, Access::Read), &folders.imports(), path).map_err(|why| {
        sw_session_host::logged::path_refused(&why);
        refused()
    })?;
    if sw_export_programs::closed(&folders, &file) {
        Err(refused())
    } else {
        Ok(file)
    }
}
