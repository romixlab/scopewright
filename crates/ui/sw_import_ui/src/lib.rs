//! The import windows (DATA-6): what a file or a pasted text is taken for, its first rows, and what becomes of each column.
//!
//! [ImportWindow] draws and answers what the person wants; it calls nothing itself. The app sends
//! `data.preview_import` and `data.import` for it, and gives the preview back.
//!
//! [FileImportWindow] is the window of a file any reader may take in (DATA-15): which reader, its settings, and what the
//! file holds. [FileImportWindow::is_for] says which of the two a file opens.
//!
//! [ManyImportWindow] is the window of many files at once: one list, the settings of each reader once, and the preview of the
//! file picked.

mod window;

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_api as _;
use sw_import_csv as _;
use sw_pcap as _;

pub use window::{
    FileImportWindow, FileImportWish, FileTakeIn, FileTakeSound, ImportSource, ImportWindow, ImportWish, ManyImportWindow, ManyImportWish,
    ManyLeftOut, ManySource, PartTaken,
};
