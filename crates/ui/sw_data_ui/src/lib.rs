//! The Data page (DATA-1): what a project keeps beside its recordings, by name and kind.
//!
//! Every action is a command of the area `data`, sent through the gate as the person at the window, the way an agent's
//! calls go; the page never changes the domain itself. [DataWidget] puts the list in the app's tiles, [Ways] takes files
//! in, and [Picked] is what the tiles of one table share.

mod empty;
mod family;
mod finder;
mod inspect;
mod limits;
mod list;
mod map;
mod moment;
mod on_pc;
mod open;
mod page;
mod picked;
mod plot;
mod reading;
mod settings;
mod table;
mod undo_words;
mod viewers;
mod ways;

// The edges of the crate map; each `as _` goes once code names the crate.
use egui_tabular as _;
use eventfull_image as _;
use eventfull_picture as _;
use eventfull_view as _;
use pulldown_cmark as _;

pub use empty::EMPTY_TITLE;
pub use family::FamilyView;
pub use limits::{Checked, lines as limit_lines};
pub use map::MapView;
pub use open::{DraggedColumn, FileSource, OpenFile, OpenGrid, OpenTable};
pub use page::{DATA_INFO, DATA_TITLE, DataPanel, DataWidget, is_data};
pub use picked::{PICKED_TABLES_MAX, Picked};
pub use plot::{Overlay, PlotView};
pub use reading::{Reader, Reading};
pub use sw_panels::Api;
pub use table::{RowsView, TableTile};
pub use viewers::FileView;
pub use ways::{DROPS_MAX, Ways};
