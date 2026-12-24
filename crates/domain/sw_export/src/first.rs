//! Texts and lists cut to the limits of the command API.

use ww_api::prelude::MaxLen;

/// The start of `text` that fits `MAX` bytes, whole characters only.
pub(crate) fn bounded<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
    let end = text.char_indices().map(|(at, c)| at + c.len_utf8()).take_while(|&end| end <= MAX).last();
    let cut = text.get(..end.unwrap_or(0)).unwrap_or_default().to_owned();
    MaxLen::new(cut).expect("cut to MAX")
}

/// The first `MAX` of `list`.
pub(crate) fn first<T, const MAX: usize>(list: impl IntoIterator<Item = T>) -> MaxLen<Vec<T>, MAX> {
    MaxLen::new(list.into_iter().take(MAX).collect()).expect("taken up to MAX")
}
