//! The models of tracks that say an orientation (TL-385): a mesh file of the project that stands in for the built-in body.
//!
//! [of_file] reads a file once for all windows. [ModelLanes] gives the model of each track to what draws the lanes.

mod lanes;
mod mesh;
mod read;

pub use lanes::{ModelLanes, OfTracks, of_tracks};
pub use mesh::{MESH_TRIANGLES_MAX, drawn};
pub use read::{Loaded, Shape, of_file};
