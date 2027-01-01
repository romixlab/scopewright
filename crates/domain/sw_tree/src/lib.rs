//! A device's interface tree from introspection: call any method, read and write any property, watch any stream
//! (DEV-5).
//!
//! The model of a device's API comes from its introspection ([device::reach]); every request goes to the device by
//! its role through the session's `devices` mount, so the gate sees each ([device::request]). A [Path] names an
//! item by ids and indices, and as text by name (`bank[0].enabled`). A [Form] is what a person fills in for a call or
//! a write; [value] shows an answer as JSON or in Rust's debug form. A [Watch] keeps a stream's latest items. [walk()]
//! finds each place a trait with a dedicated view is reached. A [Hole] is a trait whose definition this app does not know: it
//! closes its own branch and nothing else. [slots::device_slots] finds the mount slots, whose APIs the device loads at run
//! time.
//!
//! A panel that knows its device's API crate asks by name and with the crate's types: a [typed::Device], whose values
//! a [live::Model] holds. One made from a text knows names alone: [items::Items] holds what they name.

pub mod device;
pub mod form;
pub mod hole;
pub mod items;
pub mod live;
pub mod path;
pub mod slots;
pub mod typed;
pub mod value;
pub mod walk;
pub mod watch;

pub use device::{Api, DeviceError, Reached};
pub use form::{Choice, Field, Form, FormError, Group};
pub use hole::{Hole, hole_of};
pub use items::Items;
pub use live::{Change, Link, Live, Model, Plan};
pub use path::{Path, PathError, Piece, Toward, adjacent};
pub use typed::{Device, Value};
pub use value::{Shown, Style, ValueError};
pub use walk::{TraitRef, Walk, has_live_values, walk};
pub use watch::{Flow, RATE_WINDOW, Watch};
