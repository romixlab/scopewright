//! The imports of a session (DATA-6, DATA-15): a file opened once, looked at by its readers and taken into the project's
//! tables as a job.
//!
//! - [SourceFile]: what is taken in, a file of this PC or bytes in memory. What was looked at is what is read.
//! - [preview_text] and [import_text]: a text read as a table by the app's own reader, for any caller.
//! - [import_file]: a file taken in as it is, for any caller.
//! - [import_tables] and [import_recording]: a file read by an importer that a call names by its id.
//! - [Imports] and [Picked]: a file the person picked, for any reader they allowed. A program with the network that reads a
//!   file can send it away, so no one but the app's own windows gets an [Imports].
//! - [Many]: many files or the files of a folder, looked at and taken in together, as one job and one step of undo.
//! - [make]: other work that makes tables, as a job that is told, stopped and ended as an import is.
//! - [ImportHost]: the session, as an import sees it.
//!
//! Who may call, and which path a caller may name, is checked before anything here is called.

mod by_id;
#[cfg(not(target_arch = "wasm32"))]
mod folder;
mod host;
mod job;
mod keep;
mod listing;
mod many;
mod picked;
mod running;
mod several;
mod source;
mod text;
mod told;

pub use by_id::{NewTables, ReadBy, import_recording, import_tables};
#[cfg(not(target_arch = "wasm32"))]
pub use folder::FOLDER_ENTRIES_MAX;
pub use host::{FoundFile, ImportHost, NotBegun};
pub use job::{GoOn, Making, make};
pub use keep::{NewFile, import_file};
pub use many::{FILES_MAX, Given, LeftOut, Many, ManyFile};
pub use picked::{
    From, Imports, NotTaken, Part, Picked, TakeIn, can_log_reader, csv_reader, fst_reader, ghw_reader, mcap_reader, packets_reader,
    saleae_reader, sigrok_reader, sound_reader, vcd_reader,
};
pub use running::Running;
pub use several::{Several, Went};
pub use source::SourceFile;
pub use sw_data::disk::Weighs;
pub use sw_data::import::{FileBytes, ImportError, Looked, ReaderId, Seen};
pub use sw_readers::{
    CAN_LOG_EXTENSIONS, FST_EXTENSIONS, GHW_EXTENSIONS, MCAP_EXTENSIONS, PACKETS_EXTENSIONS, SIGROK_EXTENSIONS, VCD_EXTENSIONS, is_can_log,
};
pub use text::{NewText, import_text, preview_text};
pub use told::{RefusedSetting, data_error, job_error, refused_setting};
