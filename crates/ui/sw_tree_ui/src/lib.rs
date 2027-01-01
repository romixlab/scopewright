//! The generic device view (DEV-5): a device's whole API as a tree, from its introspection. Call any method, read
//! and write any property, watch any stream, send to any sink, and open a dedicated view where a `_ui` crate has one.
//!
//! Every request goes to the device by its role through the session's commands, so it passes the gate as an agent's
//! would; a dedicated view opens through `layouts.open_widget`. [`DeviceApiWidget`] puts the view in the app's tiles
//! as the kind `device-api`; [`TreePanel`] is the view itself.
//!
//! By concern: `draw` holds what one frame draws with, `level` draws the tree, `label` an item's label and an array's index, `effects` its effects' badges, `method` the call form,
//! `editor` the editor of one value, `property` reads and writes, `stream` watches and sends, `outcome` what came
//! back, `slot` the APIs loaded in the device's slots, `dedicated` the dedicated views, `header` the settings, `maker` a panel file made of some items; `state`
//! keeps what the view knows of each place, `request` and `watching` talk to the session, `due` says when to read.

mod dedicated;
mod docs;
mod draw;
mod due;
mod editor;
mod effects;
mod folding;
mod header;
mod label;
mod level;
mod maker;
mod method;
mod outcome;
mod panel;
mod property;
mod question;
mod request;
mod slot;
mod state;
mod stream;
mod watching;
mod widget;

pub use editor::ValueEditor;
pub use panel::TreePanel;
pub use state::{Arrays, Settings, Values};
pub use widget::DeviceApiWidget;
