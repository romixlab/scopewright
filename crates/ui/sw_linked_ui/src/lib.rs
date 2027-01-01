//! What the views of a project's tracks share, the timeline among them: one view context on the session's clock, so what
//! is selected or pointed at in one shows in the others ([linked], [frequency]), the project a view follows and what it
//! says once its tracks are gone ([Follow], [missing_ui]), its frames while a run grows ([Growth]), the names of lanes
//! ([names]) and what it offers the export window ([exporting]).

#[cfg(not(target_arch = "wasm32"))]
pub mod ages;
pub mod exporting;
pub mod frequency;
mod kept;
pub mod linked;
pub mod live;
pub mod names;

#[cfg(not(target_arch = "wasm32"))]
pub use exporting::{Exported, exported};
pub use kept::{REMOVED, missing_ui, remove_ui};
pub use linked::{Bound, Drawing, Follow, draws, view_context};
pub use live::Growth;
