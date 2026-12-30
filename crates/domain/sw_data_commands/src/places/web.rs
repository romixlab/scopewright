//! A browser keeps nothing for every project, and attaches nothing.

use super::project;
use crate::filled::Reply;
use crate::host::DataHost;
use sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned};
use sw_data::files::Elsewhere;
use sw_data_api::{
    BoxQueryOwned, CellBoxOwned, DataError, EntryDetailOwned, EntryPageOwned, EntryQueryOwned, FilePartOwned, NewPlaceOwned, PLACES_MAX,
    PartWanted, PathError, PlaceInfoOwned, RowPageOwned, RowQueryOwned,
};
use sw_session_api::JobId;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::Index;
use ww_si::units::Item;

fn nowhere<T>() -> Reply<T> {
    Err(CallError::Api(DataError::Path { why: PathError::NoPlace }))
}

fn no_files<T>() -> Reply<T> {
    Err(Error::unavailable(sw_session_host::calls::NO_FILES).into())
}

pub fn elsewhere(_: &impl DataHost, _: &DataRefOwned) -> Result<Elsewhere, DataError> {
    Err(DataError::Path { why: PathError::NoPlace })
}

pub async fn list(_: &impl DataHost, _: &CallContext, query: EntryQueryOwned, _: Option<DataPathOwned>) -> Reply<EntryPageOwned> {
    if query.place == DataPlaceOwned::Pc {
        Ok(sw_entries::nothing())
    } else {
        nowhere()
    }
}

pub(crate) async fn describe(_: &impl DataHost, _: &CallContext, _: DataRefOwned, _: Option<Index<Item, u32>>) -> Reply<EntryDetailOwned> {
    nowhere()
}

pub(crate) async fn rows(_: &impl DataHost, _: &CallContext, _: RowQueryOwned) -> Reply<RowPageOwned> {
    nowhere()
}

pub(crate) async fn cells(_: &impl DataHost, _: &CallContext, _: BoxQueryOwned) -> Reply<CellBoxOwned> {
    nowhere()
}

pub(crate) async fn read(_: &impl DataHost, _: &CallContext, _: DataRefOwned, _: PartWanted) -> Reply<FilePartOwned> {
    nowhere()
}

pub(crate) async fn places(_: &impl DataHost, _: &CallContext) -> Reply<MaxLen<Vec<PlaceInfoOwned>, PLACES_MAX>> {
    Ok(MaxLen::new(vec![project()]).expect("one place"))
}

pub(crate) async fn attach(_: &impl DataHost, _: &CallContext, _: NewPlaceOwned) -> Reply<()> {
    no_files()
}

pub(crate) async fn detach(_: &impl DataHost, _: &CallContext, _: String) -> Reply<()> {
    no_files()
}

pub(crate) async fn keep_on_pc(_: &impl DataHost, _: &CallContext, _: Vec<DataPathOwned>, _: bool) -> Reply<JobId> {
    no_files()
}

pub(crate) async fn take_from_pc(_: &std::sync::Arc<impl DataHost>, _: &CallContext, _: Vec<DataRefOwned>, _: bool) -> Reply<JobId> {
    no_files()
}

pub(crate) async fn rename_on_pc(_: &impl DataHost, _: &CallContext, _: DataPathOwned, _: DataPathOwned) -> Reply<()> {
    no_files()
}

pub(crate) async fn remove_on_pc(_: &impl DataHost, _: &CallContext, _: Vec<DataPathOwned>) -> Reply<()> {
    no_files()
}
