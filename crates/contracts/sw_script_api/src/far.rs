//! The list of the script texts that agents on other PCs wrote any of (AI-32).

use ww_api::prelude::*;
use ww_si::Count;
use ww_si::units::Item;

/// How full the list is. Each revision of a script is a text of its own.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct FarTextsInfo {
    /// The texts it names.
    pub count: Count<Item, u32>,
    /// The most it names.
    pub count_max: Count<Item, u32>,
    /// Whether a text found no room: each script it does not name asks before it reads a file outside the app's folders.
    pub is_full: bool,
    /// Whether it did not read whole, which makes the same scripts ask.
    pub is_unread: bool,
}
