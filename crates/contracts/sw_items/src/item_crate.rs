//! A crate of item types as a track and a run name it.

use ww_api::ww_version::{FullVersion, WireVersion};

/// A crate of item types.
///
/// It is what a track says of the crate of its type, and what a run carries so that its file defines it. Each crate of item types has one, so whoever writes its items asks no list of crates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemCrate {
    /// The crate's name and version.
    pub version: FullVersion<'static>,
    /// The wire version of its types.
    pub wire: WireVersion,
    /// The API hash of `bundle`.
    pub hash: &'static [u8],
    /// The definitions of its types, as shrink_wrap bytes.
    pub bundle: &'static [u8],
}
