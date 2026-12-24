//! Reads a capture's tracks: items in time order, their values as fields and text, a series as a signal.
//!
//! [TrackSource] is a run as it is written or kept; [TrackReader] reads the items of one of its tracks in time order;
//! [ItemDecoder] turns an item into an [ItemValue], told by the describer of its type, decoded by the API of its
//! source, or read as the numbers of a series; [Signal] measures a series track over a range.

mod decoders;
mod numbers;
mod read;
mod series;
mod signal;
mod source;
mod steps;
mod value;

pub use decoders::decoders;
pub use eventfull_view::decode::Decoders;
pub use read::{ALL_TIME, Grown, PlacedItem, ReadError, TrackReader};
pub use signal::{Signal, length_of};
pub use source::TrackSource;
pub use value::{DIGITS, END_ESTIMATED_TEXT, END_FIELD, ItemDecoder, ItemField, ItemNumber, ItemValue};
