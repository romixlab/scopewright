//! The value of an item, read from its bytes.

use ww_api::shrink_wrap::DeserializeShrinkWrapOwned;

/// The value that `value`, the bytes of an item, holds when the item's crate and path `of` are [ITEMS_CRATE](crate::ITEMS_CRATE)
/// and `path`; none for an item of another type, or one that does not read.
pub(crate) fn read<T: DeserializeShrinkWrapOwned>(path: &str, of: (&str, &str), value: &[u8]) -> Option<T> {
    if of != (crate::ITEMS_CRATE, path) {
        return None;
    }
    T::from_ww_bytes_owned(value).ok()
}
