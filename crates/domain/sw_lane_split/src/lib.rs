//! How a track of a value of any type splits into lanes (TL-381), from the description of the type alone.
//!
//! The timeline itself draws a graph per number of a struct (TRK-9). This crate finds the rest: the state of an enum or a
//! bool, what a variant, an option, a result or an array holds, and what gets no lane, each with its reason. [Split::of]
//! is pure; [Source] and [with_lane] read a store, one item at a time and only where a lane is on screen.
//!
//! [Arranged] edits how the lanes are arranged in a saved layout: their order, size, and which show (TL-389).

mod arrange;
mod bands;
mod choice;
mod field;
mod layers;
mod number;
mod part;
mod saved;
mod source;
mod value;
mod walk;
mod words;

pub use arrange::{Arranged, EDITS_TOLD_MAX, Edits, Form, LaneEdit, LaneNow, PlaceAt, Points, bank_view_id};
pub use bands::{Band, Bands, CROWD_MAX, Hold, Items, Shown, Told, bands};
pub use choice::{Choice, GraphLanes, VIEW_PREFIX, apply, chosen, shows, view_id};
pub use field::{Field, Fields, ITEMS_READ_MAX, Numbers};
pub use layers::{Lane, RecordedTo, RunEnds, with_lane};
pub use part::{Kind, LeftOut, Part, Why};
pub use saved::{Made, saved_layout, with_choice};
pub use source::{Source, Typed};
pub use value::WORD_BYTES_MAX;
pub use walk::{ARRAY_PLACES_MAX, DEPTH_MAX, LEFT_OUT_MAX, PARTS_MAX, Split};
pub use words::{READS_MAX, WORDS_KEPT_MAX, Words};
