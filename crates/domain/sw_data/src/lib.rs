//! What a project keeps beside its recordings (DATA-1): files, tables, scripts and settings by path.
//!
//! `sw_commands` answers the area `data` with it. A name from outside passes [names::check] before it is a part of a path
//! or of a file on disk.

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_api_types as _;
use ww_self as _;

pub mod boxes;
pub mod derive;
pub mod disk;
pub mod edit;
pub mod files;
#[cfg(feature = "test-support")]
pub mod fixtures;
pub mod import;
mod media;
pub mod names;
#[cfg(not(target_arch = "wasm32"))]
pub mod on_pc;
pub mod outside;
pub mod rows;
pub mod seen;
pub mod settings;
pub mod stale;
pub mod tables;
pub mod track_settings;
