//! A device's interface tree from introspection: call any method, read and write any property, watch any stream
//! (DEV-5).
//!
//! The model of a device's API comes from its introspection ([device::reach]); every request goes to the device by
//! its role through the session's `devices` mount, so the gate sees each ([device::request]). A [Path] names an
//! item by ids and indices, and as text by name (`bank[0].enabled`). A [Form] is what a person fills in for a call or
//! a write; [value] shows an answer as JSON or in Rust's debug form. A [Watch] keeps a stream's latest items. [walk()]
//! finds each place a trait with a dedicated view is reached.

pub mod device;
pub mod form;
pub mod path;
pub mod value;
pub mod walk;
pub mod watch;

pub use device::{Api, DeviceError, Reached};
pub use form::{Choice, Field, Form, FormError, Group};
pub use path::{Path, PathError, Piece, Toward, adjacent};
pub use value::{Shown, Style, ValueError};
pub use walk::{TraitRef, Walk, walk};
pub use watch::{Flow, RATE_WINDOW, Watch};
