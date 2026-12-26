//! `data`: what a project keeps beside its recordings (DATA-1).
//!
//! No project of this version holds an entry: a list is empty, no key is set, and every command that needs a store of
//! entries is refused as not built.
// TODO(DATA-1): answer from the entries of the caller's project.

use crate::process::Process;
use crate::unbuilt::refused_unbuilt;
use crate::{data_import, data_tables};
use std::sync::Arc;
use sw_api_types::{DATA_PLACE_NAME_MAX, DataPathOwned, DataPlaceOwned, DataRefOwned, DataRoot, EntryRef, TileNumber};
use sw_data_api::{
    Added, BoxQueryOwned, CellBoxOwned, CsvChoicesOwned, DataError, EntryChangeOwned, EntryDetailOwned, EntryPageOwned, EntryQueryOwned,
    FilePartOwned, FoundPageOwned, ImportFromOwned, ImportPreviewOwned, NewCellsOwned, NewDatasetOwned, NewDerivedOwned, NewImportOwned,
    NewPartOwned, NewPlaceOwned, OldItems, PATHS_MAX, PLACES_MAX, PartWanted, PathError, PlaceInfoOwned, PlotOwned, RowPageOwned,
    RowQueryOwned, SEARCH_MAX, SETTING_KEY_MAX, SETTING_VALUE_MAX, SettingPageOwned, TakeOutOwned, VersionPageOwned,
};
use sw_layouts_api::{OpenedWidgetOwned, WidgetPlace};
use sw_session_api::JobId;
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::units::Item;
use ww_si::{Bytes, Count, Index, Percent};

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

/// `why` as a command answers it.
fn path_error(why: PathError) -> CallError<DataError> {
    CallError::Api(DataError::Path { why })
}

/// Whether `under` is a folder a list may look in: a root alone, or one with folders after it.
fn is_folder(under: &DataPathOwned) -> bool {
    let path = under.0.as_str();
    let is_root = DataRoot::ALL.into_iter().any(|root| root.prefix().strip_suffix('/') == Some(path));
    is_root || DataRoot::split(path).is_some()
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

    async fn list(&self, _cx: &CallContext, query: EntryQueryOwned, _after: Option<DataPathOwned>) -> Reply<EntryPageOwned> {
        match query.place {
            DataPlaceOwned::Project | DataPlaceOwned::Pc => {}
            DataPlaceOwned::Attached(_) | DataPlaceOwned::Unknown(_) => return Err(path_error(PathError::NoPlace)),
        }
        if query.under.as_ref().is_some_and(|under| !is_folder(under)) {
            return Err(path_error(PathError::Malformed));
        }
        Ok(EntryPageOwned {
            entries: MaxLen::default(),
            left_out: Count::new(0),
            next: None,
            old: OldItems::default(),
        })
    }

    async fn describe(&self, _cx: &CallContext, _at: DataRefOwned, _from_column: Option<Index<Item, u32>>) -> Reply<EntryDetailOwned> {
        refused_unbuilt!("data.describe", None)
    }

    async fn rows(&self, cx: &CallContext, query: RowQueryOwned) -> Reply<RowPageOwned> {
        data_tables::rows(self.process, cx, query).await
    }

    async fn cells(&self, cx: &CallContext, query: BoxQueryOwned) -> Reply<CellBoxOwned> {
        data_tables::cells(self.process, cx, query).await
    }

    async fn read_file(&self, _cx: &CallContext, _at: DataRefOwned, _wanted: PartWanted) -> Reply<FilePartOwned> {
        refused_unbuilt!("data.read_file", None)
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

    async fn put_file(&self, _cx: &CallContext, _part: NewPartOwned) -> Reply<Bytes<u64>> {
        refused_unbuilt!("data.put_file", None)
    }

    async fn set(&self, _cx: &CallContext, _path: DataPathOwned, _change: EntryChangeOwned) -> Reply<()> {
        refused_unbuilt!("data.set", None)
    }

    async fn remove(&self, _cx: &CallContext, _paths: MaxLen<Vec<DataPathOwned>, PATHS_MAX>) -> Reply<()> {
        refused_unbuilt!("data.remove", None)
    }

    async fn derive(&self, _cx: &CallContext, _new: NewDerivedOwned) -> Reply<JobId> {
        refused_unbuilt!("data.derive", Some("`session.exports.start` writes the events or samples of a span to a file."))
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

    async fn versions(&self, _cx: &CallContext, _path: DataPathOwned, _before: Option<EntryRef>) -> Reply<VersionPageOwned> {
        refused_unbuilt!("data.versions", None)
    }

    async fn go_back(&self, _cx: &CallContext, _path: DataPathOwned, _version: EntryRef) -> Reply<()> {
        refused_unbuilt!("data.go_back", None)
    }

    async fn take_out(&self, _cx: &CallContext, _what: TakeOutOwned) -> Reply<JobId> {
        refused_unbuilt!("data.take_out", None)
    }

    async fn keep_on_pc(&self, _cx: &CallContext, _paths: MaxLen<Vec<DataPathOwned>, PATHS_MAX>, _replace: bool) -> Reply<JobId> {
        refused_unbuilt!("data.keep_on_pc", None)
    }

    async fn take_from_pc(&self, _cx: &CallContext, _entries: MaxLen<Vec<DataRefOwned>, PATHS_MAX>, _replace: bool) -> Reply<JobId> {
        refused_unbuilt!("data.take_from_pc", None)
    }

    async fn bring_in_old(&self, _cx: &CallContext) -> Reply<OldItems> {
        refused_unbuilt!("data.bring_in_old", None)
    }

    async fn places(&self, _cx: &CallContext) -> Reply<MaxLen<Vec<PlaceInfoOwned>, PLACES_MAX>> {
        refused_unbuilt!("data.places", None)
    }

    async fn attach(&self, _cx: &CallContext, _place: NewPlaceOwned) -> Reply<()> {
        refused_unbuilt!("data.attach", None)
    }

    async fn detach(&self, _cx: &CallContext, _name: MaxLen<String, DATA_PLACE_NAME_MAX>) -> Reply<()> {
        refused_unbuilt!("data.detach", None)
    }

    async fn settings(&self, _cx: &CallContext, _after: Option<MaxLen<String, SETTING_KEY_MAX>>) -> Reply<SettingPageOwned> {
        Ok(SettingPageOwned { settings: MaxLen::default(), next: None })
    }

    async fn set_setting(
        &self,
        _cx: &CallContext,
        _key: MaxLen<String, SETTING_KEY_MAX>,
        _value: Option<MaxLen<String, SETTING_VALUE_MAX>>,
    ) -> Reply<()> {
        refused_unbuilt!("data.set_setting", None)
    }

    async fn open_outside(&self, _cx: &CallContext, _at: DataRefOwned) -> Reply<()> {
        refused_unbuilt!("data.open_outside", None)
    }
}
