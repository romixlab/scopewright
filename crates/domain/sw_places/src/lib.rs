//! The places of data outside a project (DATA-8): what this PC keeps for every project, and what is attached.
//!
//! - [Places] lists them, attaches and detaches, finds an entry in one, and renames and removes those of this PC.
//! - [Found] is an entry found: a table or a grid in a project file, or a file to read in parts.
//! - [Keeping] copies entries of a project to this PC, [TakingIn] copies entries of a place into a project.
//!
//! Names and paths come from anyone: each part of one passes [sw_data::names::check], and what is found lies in its place
//! with all links followed. Who may call is checked before.
//!
//! Every call here may wait for a disk: none is made in a frame. The browser has no files, so the crate is empty there.
#![cfg(not(target_arch = "wasm32"))]

mod attached;
mod change;
mod copied;
mod error;
mod folder;
mod held;
mod keep;
mod pc;
mod places;
mod seconds;
mod take;

pub use attached::ATTACHED_MAX;
pub use copied::{Maker, NotCopied, Room};
pub use held::Opened;
pub use keep::Keeping;
pub use places::{Found, Places};
pub use take::{TakenScript, TakingIn};
