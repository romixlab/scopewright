//! Settings of a project (DATA-11): one value at each path `settings/<key>`, for everyone who opens it.
//!
//! What a key may be and which values it takes is not said here: a project comes from anyone, so whoever uses the values checks
//! them, also those that a hand-made project holds.

use crate::edit;
use crate::tables::store_error;
use eventfull_core::{Actor, EntryRef, PathContentOwned, PathEditOwned, PathValueOwned, PutPathOwned, TypedItemOwned};
use eventfull_store::Store;
use sw_api_types::DataRoot;
use sw_data_api::{DataError, SettingError};
use sw_items::project_setting::{PROJECT_SETTING_PATH, ProjectSettingOwned, read};
use ww_api::prelude::MaxLen;
use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
use ww_si::Count;
use ww_si::units::Item;

/// The folder of the settings.
const FOLDER: &str = "settings";
/// Most settings read of one project; far more than there are keys, and few enough for a hand-made project not to hold up who
/// opens it.
pub const SETTINGS_MAX: Count<Item, u32> = Count::new(1024);

/// A setting as a project holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stored {
    /// Its key: `timeline.fold_lanes`.
    pub key: String,
    /// Its value as TOML; none where what lies there is no value of this version.
    pub value: Option<String>,
}

/// The settings that the project of `store` holds, by key, at most [SETTINGS_MAX].
#[must_use]
pub fn values(store: &Store) -> Vec<Stored> {
    let paths = store.paths_below(FOLDER, None, SETTINGS_MAX).paths;
    let stored = |path: String| {
        let key = path.strip_prefix(DataRoot::Settings.prefix())?.to_owned();
        let value = store.path_value(&path)?;
        Some(Stored { key, value: value_of(&value) })
    };
    paths.into_iter().filter_map(stored).collect()
}

/// The value that lies at a path of a setting, as TOML.
fn value_of(value: &PathValueOwned) -> Option<String> {
    let PathContentOwned::Typed(item) = &value.content else {
        return None;
    };
    read(&item.ty.krate.crate_id, &item.ty.path, &item.value)
}

/// Whether the project of `store` sets `key`.
#[must_use]
pub fn is_set(store: &Store, key: &str) -> bool {
    store.path_value(&path_of(key)).is_some()
}

/// Sets `key` to `value`, checked by the caller, by one entry of `by`.
///
/// # Errors
///
/// [SettingError::WrongValue] for one longer than a project keeps; else what the store says.
pub fn put(store: &Store, by: Actor, key: &str, value: &str) -> Result<EntryRef, DataError> {
    store.edit_paths_as(by, vec![putting(key, value)?]).map_err(|error| store_error(&error))
}

/// The edit that sets `key` to `value`, checked by the caller, for an entry that does more than this.
///
/// # Errors
///
/// [SettingError::WrongValue] for one longer than a project keeps.
pub fn putting(key: &str, value: &str) -> Result<PathEditOwned, DataError> {
    let wrong = DataError::Setting { why: SettingError::WrongValue };
    let value = MaxLen::new(value.to_owned()).map_err(|_long| wrong)?;
    let value = ProjectSettingOwned { value }.to_ww_bytes_owned().map_err(|_unwritten| wrong)?;
    let item = TypedItemOwned { ty: sw_items::type_ref_owned(PROJECT_SETTING_PATH), value };
    let value = PathValueOwned {
        content: PathContentOwned::Typed(item),
        runs: Vec::new(),
        blobs: Vec::new(),
    };
    Ok(PathEditOwned::Put(PutPathOwned { path: path_of(key), value, moved_from: None }))
}

/// Takes `key` out of the project, by one entry of `by`.
///
/// # Errors
///
/// [PathError::NothingThere](sw_data_api::PathError::NothingThere) for a key the project does not set.
pub fn remove(store: &Store, by: Actor, key: &str) -> Result<Option<EntryRef>, DataError> {
    edit::remove(store, by, [path_of(key).as_str()], None)
}

/// The path of `key`.
fn path_of(key: &str) -> String {
    format!("{}{key}", DataRoot::Settings.prefix())
}
