//! The entries of a project as its commands tell them (DATA-1): what lies at its paths, by name, kind, size and state.
//!
//! [Entries] keeps an index over the descriptions of one project and follows its changes. A list reads no row: how many a
//! table has is said by its description, or by the index of its run while it grows.
//!
//! Every call here may wait for a disk: none is made in a frame.

mod describe;
mod facts;
mod held;
mod index;
mod others;
mod page;
mod steps;
mod told;
mod versions;

pub use describe::bare;
pub use others::{is_folder, nothing, script};
pub use page::short;
pub use steps::{AsksSteps, MayGo, StepsError, may_go, steps};
pub use told::{EditTold, told};
pub use versions::{go_back, versions};

use eventfull_store::Store;
use facts::Measured;
use held::Kept;
use index::Index;
use std::sync::{Arc, Mutex, Weak};
use sw_api_types::DataPathOwned;
use sw_data_api::{DataError, EntryDetailOwned, EntryInfoOwned, EntryPageOwned, EntryQueryOwned};
use sw_session_host::lock::locked;
use ww_si::Index as At;
use ww_si::units::Item;

/// The entries of `all` that `query` finds, the page after the entry `after`: of a place that is no project, such as a folder.
///
/// # Errors
///
/// As [Entries::page].
pub fn page_of(query: &EntryQueryOwned, after: Option<&DataPathOwned>, all: Vec<EntryInfoOwned>) -> Result<EntryPageOwned, DataError> {
    page::page_of(query, after.map(|path| path.0.as_str()), all)
}

/// The entries of the project that a session has open.
#[derive(Default)]
pub struct Entries(Mutex<Option<Held>>);

/// What is known of the entries of one store.
struct Held {
    store: Weak<Store>,
    index: Index,
    measured: Measured,
    kept: Kept,
}

impl Entries {
    /// The entries of `store` that `query` finds, the page after the entry `after`. `others` are entries that lie elsewhere
    /// than at a path of the store, such as the scripts: they are searched and sorted with the rest.
    ///
    /// # Errors
    ///
    /// [PathError::NothingThere](sw_data_api::PathError::NothingThere) for an `after` that the query does not find any more,
    /// where the order is not that of the paths.
    pub fn page(
        &self,
        store: &Arc<Store>,
        query: &EntryQueryOwned,
        after: Option<&DataPathOwned>,
        others: Vec<EntryInfoOwned>,
    ) -> Result<EntryPageOwned, DataError> {
        page::page(self, store, query, after.map(|path| path.0.as_str()), others)
    }

    /// The entry at `path` of `store` in full, its columns from the one at `from` on. What the cells hold is read once: a
    /// table that grew is read from where the last look ended.
    ///
    /// # Errors
    ///
    /// [PathError::NothingThere](sw_data_api::PathError::NothingThere). One that is damaged says so in its state.
    pub fn describe(&self, store: &Arc<Store>, path: &DataPathOwned, from: Option<At<Item, u32>>) -> Result<EntryDetailOwned, DataError> {
        describe::describe(self, store, path.0.as_str(), from)
    }

    /// What `ask` makes of what is known of `store`, brought up to date first. What was known of another store goes.
    fn with<R>(&self, store: &Arc<Store>, ask: impl FnOnce(&mut Held) -> R) -> R {
        let mut held = locked(&self.0);
        if held.as_ref().is_some_and(|held| !core::ptr::eq(held.store.as_ptr(), Arc::as_ptr(store))) {
            *held = None;
        }
        let held = held.get_or_insert_with(|| Held {
            store: Arc::downgrade(store),
            index: Index::new(store),
            measured: Measured::default(),
            kept: Kept::default(),
        });
        if held.index.follow(store) {
            held.measured.keep(&held.index);
            held.kept.keep(&held.index);
        }
        ask(held)
    }
}
