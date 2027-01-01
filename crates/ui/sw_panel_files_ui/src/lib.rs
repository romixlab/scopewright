//! A panel file of a project (DEV-41) in a tile, drawn with the widgets of the device panels.
//!
//! The file lies at `files/panels/NAME.kdl`. [PanelFileWidget] follows it: a change shows as it is saved, and a bad
//! text names its line while the last good panel stays. `sw_panel_files` reads the file and checks it against a device;
//! here each part gets its value, its state and its widget.
//!
//! The panel grants nothing. Each device it names is a `DevicePanel`, so a value is set by the same command, through
//! the same gate and with the same question as in the panels of the app. And before the first value it sets, the person
//! allows the panel with the list of what it sets.
//!
//! - `tile`: the file, its text and its trouble.
//! - `view`: the panel: its devices, settings and values, and what was asked for.
//! - `parts`: what each part shows and why it is off, worked out again only when something it depends on moved.
//! - `draw`, `leaves` and `course`: the widgets.
//! - `arrange` and `moves`: the boards of its grids and free areas, and how a step of the person gets into the text.
//! - `hands` and `nest`: a part that is picked, removed or dropped, and which board is arranged.
//! - `palette` and `stock`: the list of the parts that can be added, and the APIs of the connected devices for it.

mod allowed;
mod arrange;
mod ask;
mod course;
mod draw;
mod entries;
mod hands;
mod leaves;
mod moves;
mod nest;
mod palette;
mod parts;
mod seats;
mod settings;
mod stock;
mod tile;
mod view;
mod widget;

pub use widget::{PANEL_FILE, PanelFileWidget};
