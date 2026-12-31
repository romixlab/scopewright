//! Fields of tracks in the views of the timeline (TL-381, TL-383).
//!
//! - [Splits]: the lanes that the parts of a track's items have, the lanes of fields put there, and the drops of a field
//!   that is dragged over the timeline;
//! - [PairRead]: the path of an XY view of two channels, read a step a frame, at most as long as [samples_max] says;
//! - [FieldPath]: such a path with a field on an axis; [on_axes] tells what the axes show ([Shows]).

mod split;
mod xy_fields;
mod xy_read;

#[cfg(not(target_arch = "wasm32"))]
pub use split::{Choosing, command};
pub use split::{Splits, along_axis};
pub use xy_fields::{FieldPath, Shows, label, on_axes, pair_of, runs_of};
pub use xy_read::{PairRead, XyFailure, give_xy_samples_max, samples_max, shift_of};
