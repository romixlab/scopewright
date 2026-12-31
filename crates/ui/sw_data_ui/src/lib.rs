//! The Data page (DATA-1): what a project keeps beside its recordings, by name and kind.
//!
//! Every action is a command of the area `data`, sent through the gate as the person at the window, the way an agent's
//! calls go; the page never changes the domain itself. [DataWidget] puts the page in the app's tiles, [pile_ui] and
//! [size_ui] ask about what comes in, [DataWish] is what the page asks the app to open, and [Picked] is what the tiles of one table share.

mod acts;
mod bar;
mod controls;
mod detail;
mod edit;
mod empty;
mod entry;
mod family;
mod file;
mod finder;
mod followed;
mod inspect;
mod kind;
mod limits;
mod list;
mod map;
mod module_menu;
mod moment;
mod open;
mod page;
mod picked;
mod picks;
mod plot;
mod reading;
mod reads;
mod row;
mod rows;
mod settings;
mod steps_menu;
mod table;
mod undo_words;
mod viewers;
mod ways;
mod wish;

pub use empty::EMPTY_TITLE;
pub use entry::{EntryPanel, EntryWidget};
pub use family::FamilyView;
pub use file::{FileSource, OpenFile};
pub use followed::{FindElsewhere, Followed, InFront, Look, Opened};
pub use inspect::AskedAgain;
pub use limits::{Checked, lines as limit_lines};
pub use map::MapView;
pub use module_menu::ModuleMenu;
pub use moment::RowTimes;
pub use open::{OpenGrid, OpenTable, name_of};
pub use page::{DATA_INFO, DATA_TITLE, DataPanel, DataWidget, is_data};
pub use picked::{PICKED_TABLES_MAX, Picked};
pub use plot::{Drawn, DrawnFields, DrawnOn, Overlay, PlotView, drawing_has_keys};
pub use reading::{Reader, Reading};
pub use reads::{Detail, DetailAsked, ReadDetail, ReadEntries, Reading as ReadingEntries, ReadingDetail};
pub use steps_menu::{StepsMenu, StepsWish};
pub use sw_panels::Api;
pub use sw_recipe_ui::StepName;
pub use table::{RowsView, TableTile};
pub use undo_words::{UndoEdit, UndoWay, undo_help, undo_refused, undo_title};
pub use viewers::FileView;
pub use ways::{DROPS_MAX, PileAnswer, SizeAnswer, Weighed, kept_as_it_is, pile_ui, size_ui};
#[cfg(not(target_arch = "wasm32"))]
pub use wish::export_entry;
pub use wish::{DataWish, TimelineWish, show_entry, take_wish};
