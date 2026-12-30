//! `data`: what a project keeps beside its recordings (DATA-1).
//!
//! Tables, grids and scripts are listed, tables and grids made and read. No key is set, and a command whose part is missing
//! is refused as not built.

use crate::process::Process;
use crate::{data_derive, data_entries, data_files, data_import, data_places, data_settings, data_tables};
use std::sync::Arc;
use sw_api_types::{DATA_PLACE_NAME_MAX, DataPathOwned, DataPlaceOwned, DataRefOwned, EntryRef, TileNumber};
use sw_data_api::{
    Added, BoxQueryOwned, CellBoxOwned, CsvChoicesOwned, DataError, EntryChangeOwned, EntryDetailOwned, EntryPageOwned, EntryQueryOwned,
    FilePartOwned, FoundPageOwned, ImportFromOwned, ImportPreviewOwned, NewCellsOwned, NewDatasetOwned, NewDerivedOwned, NewImportOwned,
    NewPartOwned, NewPlaceOwned, OldItems, PATHS_MAX, PLACES_MAX, PartWanted, PlaceInfoOwned, PlotOwned, RowPageOwned, RowQueryOwned,
    SEARCH_MAX, SETTING_KEY_MAX, SETTING_VALUE_MAX, SettingPageOwned, TakeOutOwned, VersionPageOwned,
};
use sw_layouts_api::{OpenedWidgetOwned, WidgetPlace};
use sw_session_api::JobId;
use sw_session_host::refused_unbuilt;
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::units::Item;
use ww_si::{Bytes, Index, Percent};

/// What a command on data answers.
type Reply<T> = Result<T, CallError<DataError>>;

/// The area `data` of a caller.
pub struct DataArea<'a> {
    process: &'a Arc<Process>,
}

impl<'a> DataArea<'a> {
    pub(crate) fn new(process: &'a Arc<Process>) -> Self {
        Self { process }
    }
}

impl sw_data_api::Data for DataArea<'_> {
    type Steps<'a>
        = crate::data_steps::StepsLevel<'a>
    where
        Self: 'a;

    fn steps(&self) -> crate::data_steps::StepsLevel<'_> {
        crate::data_steps::StepsLevel::new(self.process)
    }

    type Recipes<'a>
        = crate::data_recipes::RecipesLevel<'a>
    where
        Self: 'a;

    fn recipes(&self) -> crate::data_recipes::RecipesLevel<'_> {
        crate::data_recipes::RecipesLevel::new(self.process)
    }

    async fn list(&self, cx: &CallContext, query: EntryQueryOwned, after: Option<DataPathOwned>) -> Reply<EntryPageOwned> {
        data_entries::list(self.process, cx, query, after).await
    }

    async fn describe(&self, cx: &CallContext, at: DataRefOwned, from_column: Option<Index<Item, u32>>) -> Reply<EntryDetailOwned> {
        data_entries::describe(self.process, cx, at, from_column).await
    }

    async fn rows(&self, cx: &CallContext, query: RowQueryOwned) -> Reply<RowPageOwned> {
        data_tables::rows(self.process, cx, query).await
    }

    async fn cells(&self, cx: &CallContext, query: BoxQueryOwned) -> Reply<CellBoxOwned> {
        data_tables::cells(self.process, cx, query).await
    }

    async fn read_file(&self, cx: &CallContext, at: DataRefOwned, wanted: PartWanted) -> Reply<FilePartOwned> {
        data_files::read(self.process, cx, at, wanted).await
    }

    async fn search_files(
        &self,
        _cx: &CallContext,
        _place: DataPlaceOwned,
        _under: Option<DataPathOwned>,
        _text: MaxLen<String, SEARCH_MAX>,
    ) -> Reply<JobId> {
        refused_unbuilt!("data.search_files", None)
    }

    async fn found_in_files(&self, _cx: &CallContext, _search: JobId, _from: Option<Index<Item, u32>>) -> Reply<FoundPageOwned> {
        refused_unbuilt!("data.found_in_files", None)
    }

    async fn create(&self, cx: &CallContext, new: NewDatasetOwned) -> Reply<()> {
        data_tables::create(self.process, cx, new).await
    }

    async fn append(&self, cx: &CallContext, path: DataPathOwned, at: Option<Index<Item, u64>>, cells: NewCellsOwned) -> Reply<Added> {
        data_tables::append(self.process, cx, path, at, cells).await
    }

    async fn finish(&self, cx: &CallContext, path: DataPathOwned) -> Reply<()> {
        data_tables::finish(self.process, cx, path).await
    }

    async fn put_file(&self, cx: &CallContext, part: NewPartOwned) -> Reply<Bytes<u64>> {
        data_files::put(self.process, cx, part).await
    }

    async fn set(&self, cx: &CallContext, path: DataPathOwned, change: EntryChangeOwned) -> Reply<()> {
        data_files::set(self.process, cx, path, change).await
    }

    async fn remove(&self, cx: &CallContext, paths: MaxLen<Vec<DataPathOwned>, PATHS_MAX>) -> Reply<()> {
        data_files::remove(self.process, cx, paths.into_inner()).await
    }

    async fn derive(&self, cx: &CallContext, new: NewDerivedOwned) -> Reply<JobId> {
        data_derive::derive(self.process, cx, new).await
    }

    async fn preview_import(&self, cx: &CallContext, from: ImportFromOwned, choices: Option<CsvChoicesOwned>) -> Reply<ImportPreviewOwned> {
        data_import::preview(self.process, cx, from, choices).await
    }

    async fn import(&self, cx: &CallContext, new: NewImportOwned) -> Reply<JobId> {
        data_import::import(self.process, cx, new).await
    }

    async fn open(
        &self,
        _cx: &CallContext,
        _at: DataRefOwned,
        _place: Option<WidgetPlace>,
        _tile: Option<TileNumber>,
        _share: Option<Percent<u8>>,
    ) -> Reply<OpenedWidgetOwned> {
        refused_unbuilt!("data.open", None)
    }

    async fn plot(
        &self,
        _cx: &CallContext,
        _at: DataRefOwned,
        _plot: Option<PlotOwned>,
        _place: Option<WidgetPlace>,
        _tile: Option<TileNumber>,
        _share: Option<Percent<u8>>,
    ) -> Reply<OpenedWidgetOwned> {
        refused_unbuilt!("data.plot", None)
    }

    async fn versions(&self, cx: &CallContext, path: DataPathOwned, before: Option<EntryRef>) -> Reply<VersionPageOwned> {
        data_entries::versions(self.process, cx, path, before).await
    }

    async fn go_back(&self, cx: &CallContext, path: DataPathOwned, version: EntryRef) -> Reply<()> {
        data_entries::go_back(self.process, cx, path, version).await
    }

    async fn take_out(&self, cx: &CallContext, what: TakeOutOwned) -> Reply<JobId> {
        data_files::take_out(self.process, cx, what).await
    }

    async fn keep_on_pc(&self, cx: &CallContext, paths: MaxLen<Vec<DataPathOwned>, PATHS_MAX>, replace: bool) -> Reply<JobId> {
        data_places::keep_on_pc(self.process, cx, paths.into_inner(), replace).await
    }

    async fn take_from_pc(&self, cx: &CallContext, entries: MaxLen<Vec<DataRefOwned>, PATHS_MAX>, replace: bool) -> Reply<JobId> {
        data_places::take_from_pc(self.process, cx, entries.into_inner(), replace).await
    }

    async fn bring_in_old(&self, cx: &CallContext) -> Reply<OldItems> {
        data_settings::bring_in_old(self.process, cx).await
    }

    async fn places(&self, cx: &CallContext) -> Reply<MaxLen<Vec<PlaceInfoOwned>, PLACES_MAX>> {
        data_places::places(self.process, cx).await
    }

    async fn attach(&self, cx: &CallContext, place: NewPlaceOwned) -> Reply<()> {
        data_places::attach(self.process, cx, place).await
    }

    async fn detach(&self, cx: &CallContext, name: MaxLen<String, DATA_PLACE_NAME_MAX>) -> Reply<()> {
        data_places::detach(self.process, cx, name.into_inner()).await
    }

    async fn settings(&self, cx: &CallContext, after: Option<MaxLen<String, SETTING_KEY_MAX>>) -> Reply<SettingPageOwned> {
        data_settings::list(self.process, cx, after.as_deref().map(String::as_str))
    }

    async fn set_setting(
        &self,
        cx: &CallContext,
        key: MaxLen<String, SETTING_KEY_MAX>,
        value: Option<MaxLen<String, SETTING_VALUE_MAX>>,
    ) -> Reply<()> {
        data_settings::set(self.process, cx, key.into_inner(), value.map(MaxLen::into_inner)).await
    }

    async fn open_outside(&self, cx: &CallContext, at: DataRefOwned) -> Reply<()> {
        data_files::open_outside(&self.process, cx, at).await
    }

    async fn rename_on_pc(&self, cx: &CallContext, path: DataPathOwned, to: DataPathOwned) -> Reply<()> {
        data_places::rename_on_pc(self.process, cx, path, to).await
    }

    async fn remove_on_pc(&self, cx: &CallContext, paths: MaxLen<Vec<DataPathOwned>, PATHS_MAX>) -> Reply<()> {
        data_places::remove_on_pc(self.process, cx, paths.into_inner()).await
    }

    async fn create_whole(&self, cx: &CallContext, new: NewDatasetOwned, cells: NewCellsOwned) -> Reply<()> {
        data_tables::create_whole(self.process, cx, new, cells).await
    }
}
