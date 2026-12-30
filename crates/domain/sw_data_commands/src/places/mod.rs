//! `data.places`, `attach`, `detach`, `keep_on_pc`, `take_from_pc`, and what the reads of the area answer of another place than
//! the project (DATA-8).
//!
//! What they do is [sw_places]'. Here is who calls, on which project, and a thread that may wait for the disk. A browser has no
//! other place.

#[cfg(not(target_arch = "wasm32"))]
mod copies;
#[cfg(not(target_arch = "wasm32"))]
mod pc;
#[cfg(target_arch = "wasm32")]
mod web;

#[cfg(not(target_arch = "wasm32"))]
pub(crate) use copies::{keep_on_pc, take_from_pc};
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use pc::{attach, cells, describe, detach, needed, places, read, remove_on_pc, rename_on_pc, rows};
#[cfg(not(target_arch = "wasm32"))]
pub use pc::{elsewhere, list};
#[cfg(target_arch = "wasm32")]
pub(crate) use web::{attach, cells, describe, detach, keep_on_pc, places, read, remove_on_pc, rename_on_pc, rows, take_from_pc};
#[cfg(target_arch = "wasm32")]
pub use web::{elsewhere, list};

use sw_api_types::DataPlaceOwned;
use sw_data_api::PlaceInfoOwned;

/// The project as a place.
fn project() -> PlaceInfoOwned {
    PlaceInfoOwned { place: DataPlaceOwned::Project, path: None, is_here: true }
}
