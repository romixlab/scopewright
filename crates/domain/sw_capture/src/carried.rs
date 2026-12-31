//! The API bundles the runs of a store carry, so that a file defines the types its tracks name.

use sw_items::ItemCrate;
use ww_version::FullVersionOwned;

/// An API bundle every run carries.
#[derive(Clone, Debug)]
pub(crate) struct Carried {
    /// The item crate it defines.
    pub(crate) krate: FullVersionOwned,
    /// Its API hash, as a track names it.
    pub(crate) hash: Vec<u8>,
    /// The bundle, encoded.
    pub(crate) bundle: Vec<u8>,
}

impl Carried {
    /// That of the crate of item types `items`.
    pub(crate) fn of(items: &ItemCrate) -> Self {
        Self {
            krate: items.version.make_owned(),
            hash: items.hash.to_vec(),
            bundle: items.bundle.to_vec(),
        }
    }
}
