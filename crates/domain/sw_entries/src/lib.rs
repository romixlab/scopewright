//! The entries of a project as its commands tell them (DATA-1): what lies at its paths, by name, kind, size and state.
//!
//! [Entries] keeps an index over the descriptions of one project and follows its changes. A list reads no row: how many a
//! table has is said by its description, or by the index of its run while it grows.
//!
//! Every call here may wait for a disk: none is made in a frame.

mod facts;
mod index;
mod page;

use eventfull_store::Store;
use facts::Measured;
use index::Index;
use std::sync::{Arc, Mutex, Weak};
use sw_api_types::DataPathOwned;
use sw_data_api::{DataError, EntryInfoOwned, EntryPageOwned, EntryQueryOwned};
use sw_session_host::lock::locked;

/// The entries of the project that a session has open.
#[derive(Default)]
pub struct Entries(Mutex<Option<Held>>);

/// What is known of the entries of one store.
struct Held {
    store: Weak<Store>,
    index: Index,
    measured: Measured,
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
        });
        if held.index.follow(store) {
            held.measured.keep(&held.index);
        }
        ask(held)
    }
}
