//! Reads a capture's tracks: items in time order, their values as fields and text, a series as a signal.
//!
//! [TrackSource] is a run as it is written or kept; [TrackReader] reads the items of one of its tracks in time order;
//! [ItemDecoder] turns an item into an [ItemValue], told by the describer of its type, decoded by the API of its
//! source, or read as the numbers of a series; [ItemColumns] are the fields of a type as columns; [Signal]
//! measures a series track over a range; [SampleReader] decodes its samples into buffers the caller gives;
//! [UncertaintyFrom] is where the uncertainty of a track's values comes from.

mod bank;
mod columns;
mod decoders;
mod into_value;
mod numbered;
mod numbers;
mod pace;
mod read;
mod samples;
mod series;
mod signal;
mod source;
mod steps;
mod stored;
mod typed;
mod uncertain;
mod value;

pub use bank::{SignalStep, is_stated, signal_path};
pub use columns::{ColumnKind, FIELDS_COLUMN, FieldCell, FieldColumn, ItemColumns, OTHER_FIELDS_COLUMN};
pub use decoders::decoders;
pub use eventfull_view::decode::Decoders;
pub use into_value::{Step, held_at};
pub use numbered::{NumberedItem, Ordinals};
pub use read::{ALL_TIME, Grown, PlacedItem, ReadError, TrackReader};
pub use samples::{Number, PIECES_MAX, PointAxis, Reach, SamplePiece, SampleReader, SamplesError, is_numbers, unit_of};
pub use signal::{Signal, length_of};
pub use source::TrackSource;
pub use stored::StoredError;
pub use uncertain::{Accuracy, SPREAD, UncertaintyFrom, spread_of, spread_relation, spreads, uncertainty_words, with_uncertainty};
pub use value::{DIGITS, END_ESTIMATED_TEXT, END_FIELD, ItemDecoder, ItemField, ItemNumber, ItemValue};
