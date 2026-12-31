//! The session's data as files of other programs (FILE-15).
//!
//! [open] gives the data a command names, [Modules] what it can be written as, [offers()] what of a track goes with
//! which and [table_offers] what of a table. [Modules::choose] is a format with the settings in force, [preview()] how
//! the file will look and [text] its cells for the clipboard. [ready] names the files a format writes, and
//! [Ready::write] writes them.

mod about;
mod datasets;
mod error;
mod first;
mod frames;
mod items;
mod kinds;
mod lane;
mod levels;
mod listed;
mod losses;
mod module_error;
mod modules;
mod offers;
mod opened;
mod origin;
mod preview;
mod raw;
mod series;
mod settings;
mod spectrogram;
mod spectrum;
mod starts;
mod table;

pub use error::{OpenError, WriteError};
pub use eventfull_export_host::{BlockModule, Cell, ExportError, Output, Progress, Rows, Source, SourceError, api, is_there};
pub use items::fields;
pub use kinds::{check, open};
pub use lane::reach;
pub use module_error::ModuleError;
pub use modules::{BUILT_IN, Chosen, InUseProgram, Installed, Modules, Pace};
pub use offers::{offers, table_offers};
pub use opened::{Opened, Ready, ready};
pub use origin::Origin;
pub use preview::{Asked, preview, text, text_format};
pub use settings::{Layers, checked, defaults, to_toml};
pub use starts::{Program, StartFailed, StartedBy, Starts, Stopping};
