//! What a project keeps beside its recordings (DATA-1): files, tables, scripts and settings by path.
//!
//! `sw_commands` answers the area `data` with it. A name from outside passes [names::check] before it is a part of a path
//! or of a file on disk.

// The edges of the crate map; each `as _` goes once code names the crate.
use eventfull_dataset as _;
use sw_api_types as _;
use sw_data_api as _;
use sw_import_csv as _;
use sw_link as _;
use sw_process as _;
use ww_api as _;
use ww_self as _;
use ww_si as _;

pub mod boxes;
pub mod derive;
pub mod describe;
pub mod disk;
pub mod files;
#[cfg(feature = "test-support")]
pub mod fixtures;
pub mod import;
pub mod list;
pub mod names;
pub mod on_pc;
pub mod rows;
pub mod search;
pub mod settings;
pub mod stale;
pub mod tables;
pub mod versions;
