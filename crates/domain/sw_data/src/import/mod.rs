//! Taking a file or a pasted table in, in a process of its own (DATA-6).
//!
//! On Linux that process has no files and no network, as far as the kernel can take them away. Windows and macOS do not take
//! them away: there it is the time of each answer that is limited, and on Windows the memory too. `sw_process` has the table.
//!
//! The text comes from a stranger, so the app never looks into it. It reads the bytes, sends them to the worker's
//! program in pieces, checks what comes back and hands it to a [TableSink].
//!
//! - [Importer]: starts the process. [Importer::preview] shows how a text reads, [Importer::start] takes it in.
//! - [Import]: one table on its way, a bounded [step](Import::step) at a time, or [run](Import::run) to its end.
//! - [TableSink]: where the table goes. One that is dropped before [TableSink::list] leaves nothing behind.
//! - [serve]: the other side, called by the worker's program once it is confined.
//!
//! A file of any kind is read by a module of readers (DATA-15), the app's own or a program of the person's:
//!
//! - [Importer::offers] says who may take a file, [Importer::look] what is in it, [Importer::read] takes parts of it in.
//! - [FileBytes]: the file. Whoever reads it asks the app for bytes at an offset, and gets them from this file alone.
//! - The app's own readers run in the worker's program, a program of the person's runs by itself. Both are asked over the
//!   same link of modules, and neither is told where the file is.
//! - What is taken in is what the person [saw](Seen): another version of the file, or other parts in it, are refused.
//! - A module that ends, hangs, gives too much or breaks its contract ends that import with a [ModuleError].
//!
//! The app asks, and the process answers all of it before the next question. So neither side writes while the other
//! waits to write, and no queue grows: at most a piece of [message::PIECE_MAX] bytes and three blocks of cells are on
//! their way. On the web there are no processes: the same reader runs in place there, behind the same types.

mod columns;
mod convert;
mod desk;
mod error;
mod file;
mod first;
mod importer;
#[cfg(any(target_arch = "wasm32", feature = "test-support"))]
mod in_turns;
mod job;
#[cfg(not(target_arch = "wasm32"))]
mod lane;
mod look;
pub mod message;
mod module_error;
mod offers;
mod opened;
#[cfg(not(target_arch = "wasm32"))]
mod own;
#[cfg(all(not(target_arch = "wasm32"), feature = "test-support"))]
mod played;
mod read;
mod recordings;
mod sink;
mod talk;
mod together;
mod wait;

pub use desk::serve;
pub use error::{FileChange, ImportError};
pub use eventfull_reader_api::{RecordingOwned, RestOwned, StartOwned};
pub use file::{FileBytes, file_info};
pub use importer::{Importer, preview};
pub use job::{Import, Imported, Progress, Step};
pub(crate) use look::{unlike, without_unseen};
pub use module_error::{ModuleError, ModuleFault};
pub use opened::{FIRST_ROWS_MAX, FileVersion, Looked, Offered, ReadAs, ReaderId, ReaderOffer, Seen};
#[cfg(not(target_arch = "wasm32"))]
pub use own::READERS_ARG;
pub use recordings::Recorded;
pub use sink::{SinkError, TableSink, put};
pub use sw_import_csv::Report;

/// The argument that starts the worker's program as the reader of an import.
pub const IMPORT_ARG: &str = "import";

/// What the process of an import takes where the app holds the limit (Windows and macOS): that of its reader and 64 MiB
/// besides.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) const IMPORT_MEMORY_MAX: ww_si::Bytes<u64> = ww_si::Bytes::new(sw_link::MEMORY_MAX.get() + (64 << 20));
