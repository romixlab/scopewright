//! Taking a file or a pasted table in, in a process of its own that has no files and no network (DATA-6).
//!
//! The text comes from a stranger, so the app never looks into it. It reads the bytes, sends them to the worker's
//! program in pieces, checks what comes back and hands it to a [TableSink].
//!
//! - [Importer]: starts the process. [Importer::preview] shows how a text reads, [Importer::start] takes it in.
//! - [Import]: one table on its way, a bounded [step](Import::step) at a time, or [run](Import::run) to its end.
//! - [TableSink]: where the table goes. One that is dropped before [TableSink::whole] leaves nothing behind.
//! - [serve]: the other side, called by the worker's program once it is confined.
//!
//! The app asks, and the process answers all of it before the next question. So neither side writes while the other
//! waits to write, and no queue grows: at most a piece of [message::PIECE_MAX] bytes and three blocks of cells are on
//! their way. On the web there are no processes: the same reader runs in place there, behind the same types.

// The import of any reader names them.
use sw_modules as _;
use sw_readers as _;

mod columns;
mod convert;
mod desk;
mod error;
mod importer;
mod job;
#[cfg(not(target_arch = "wasm32"))]
mod lane;
mod look;
pub mod message;
mod opened;
mod sink;
mod talk;

pub use desk::serve;
pub use error::ImportError;
pub use importer::{Importer, preview};
pub use job::{Import, Imported, Progress, Step};
pub use opened::{FIRST_ROWS_MAX, Looked, Offered, ReadAs, ReaderId, ReaderOffer};
pub use sink::{SinkError, TableSink};
pub use sw_import_csv::Report;

/// The argument that starts the worker's program as the reader of an import.
pub const IMPORT_ARG: &str = "import";
