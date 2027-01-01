//! The Orientation view (TL-385): the model of a track that says an orientation, large, as the track has it under the pointer, at the
//! playhead or now.
//!
//! It is the widget kind [ORIENTATION_VIEW], opened on a track, by "Show large" in the menu of its lane or by `layouts.open_widget`.
//! "Find from the data" ranks what the numbers may mean, and three motions say how the sensor sits on its thing (TL-386). The person
//! picks an answer, and only then it is kept.
//!
//! What the numbers mean is found by [sw_turns], as the lane finds it. Where the track has no value the view says why and draws no
//! model.

mod asking;
mod body;
mod choice;
mod finding;
mod keeping;
mod motions;
mod panel;
mod reading;
mod widget;

pub use sw_turns::ORIENTATION_VIEW;
pub use widget::{OrientationWidget, is_orientation};
