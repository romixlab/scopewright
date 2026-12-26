//! The settings of a module as a form (DATA-19).
//!
//! A module gives a model of each of its settings groups. The form is made from it, so a module the app has never seen
//! gets the same rows as one of its own: names, units, ranges and documentation.
//!
//! - [ModuleForm]: the groups a step or a reader uses, with what a person set over the module's own.
//! - [GroupForm] and [edit()]: the parts, for a window with more layers, as the export window is.

mod edit;
mod fields;
mod form;
mod group;
mod slider;

pub use edit::{Draft, Drafts, Edited, about, edit, is_own, named};
pub use fields::{Field, Groups, get, set, text, unknown};
pub use form::{ModuleForm, Refused};
pub use group::{Fields, GroupForm, InForce, Layer, Row, joined};
