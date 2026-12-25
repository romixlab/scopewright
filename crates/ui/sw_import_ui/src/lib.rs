//! The import windows (DATA-6): what a file or a pasted text is taken for, its first rows, and what becomes of each column.
//!
//! [ImportWindow] draws and answers what the person wants; it calls nothing itself. The app sends
//! `data.preview_import` and `data.import` for it, and gives the preview back.

mod window;

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_api as _;
use sw_api_types as _;
use sw_data as _;
use sw_import_csv as _;
use sw_panels as _;
use sw_pcap as _;
use ve_basics as _;
use ve_theme as _;
use ww_api as _;

pub use window::{ImportSource, ImportWindow, ImportWish};
