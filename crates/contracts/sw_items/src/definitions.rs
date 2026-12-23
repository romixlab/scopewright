//! The definitions of the item types here, made from this source when the crate compiles (PLAT-77): what a run carries
//! so that its file says what each of its items is.

#[cfg(feature = "std")]
use eventfull_core::TypeRefOwned;

ww_api::source_bundle!();

/// The item type at `path` here, as an item or a track names it: by the crate's version, its wire version and
/// [SOURCE_API_HASH], the hash of the bundle that defines it.
#[cfg(feature = "std")]
pub fn type_ref_owned(path: &str) -> TypeRefOwned {
    TypeRefOwned {
        bundle: SOURCE_API_HASH.to_vec(),
        krate: crate::ITEMS_VERSION.make_owned(),
        path: path.into(),
        wire: Some(crate::WIRE),
    }
}
