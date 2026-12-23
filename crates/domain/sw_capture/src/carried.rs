//! The API bundles the runs of a store carry, so that a file defines the types its tracks name.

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
    /// That of the app's own items, `sw_items`.
    pub(crate) fn items() -> Self {
        Self {
            krate: sw_items::ITEMS_VERSION.make_owned(),
            hash: sw_items::definitions::SOURCE_API_HASH.to_vec(),
            bundle: sw_items::definitions::SOURCE_BUNDLE.to_vec(),
        }
    }
}
