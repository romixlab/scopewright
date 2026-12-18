//! Reads a capture's tracks: items in time order, their values as fields and text, a series as a signal.
//!
//! [TrackReader] reads the items of an events track in time order; [ItemDecoder] turns an item's payload into an
//! [ItemValue], told by the describer of its type or decoded by the API of its source; [Signal] measures a series
//! track over a range.

mod read;
mod signal;
mod value;

pub use read::{ALL_TIME, Grown, PlacedItem, ReadError, TrackReader};
pub use signal::{Signal, length_of};
pub use value::{DIGITS, END_ESTIMATED_TEXT, END_FIELD, ItemDecoder, ItemField, ItemValue};
