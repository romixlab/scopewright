//! The plots of a project's tables: columns over each other, families of tables, maps of grids and the charts of the
//! sciences (DATA-5, DATA-10, DATA-21).
//!
//! [PlotView], [FamilyView], [MapView] and [kind::KindView] each draw a table or a grid that is open in a tile, [OpenTable]
//! or [OpenGrid]. They read it through a [Reader], off the frame. [Picked] is what the tiles of one table share, and
//! [controls] is the bar over each of them. No view opens an entry or sends a command: the one that holds it does.

pub mod controls;
mod family;
pub mod kind;
mod limits;
mod map;
mod open;
mod others;
mod picked;
mod plot;
mod reading;
mod rows;

pub use family::FamilyView;
pub use limits::{Checked, lines as limit_lines};
pub use map::{MapView, number as number_text};
pub use open::{OpenGrid, OpenTable, name_of};
pub use picked::Picked;
#[cfg(not(target_arch = "wasm32"))]
pub use plot::StillPlot;
pub use plot::{Drawn, DrawnFields, DrawnOn, Overlay, PlotView, drawing_has_keys, point_at_row, pointed_row};
pub use reading::{Reader, Reading};
