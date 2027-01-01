//! The captures of other logic analyzers (FILE-39): sigrok session files (`.sr`) and the exports of Saleae Logic 2.
//!
//! - [sigrok] reads a session file: a ZIP file with a text that describes the capture and its samples in chunks.
//! - [saleae] reads the documented binary and CSV exports of Logic 2, and says for a `.sal` file which export to make.
//! - [zip] finds the files of a ZIP file and unpacks them piece by piece.
//! - [lane] is where digital channels go, as a capture of a device puts them: one lane, and a mark that names the channels.
//! - [add] puts both readers into a module of file readers.
//!
//! A file is untrusted: every length is checked before its use and every count has a limit named `_MAX`. A damaged or cut
//! file is read as far as it goes, and whatever is not read is told with the reason.

mod curve;
pub mod lane;
mod recording;
pub mod saleae;
pub mod sigrok;
mod told;
pub mod zip;

use eventfull_reader_module::Module;

pub use saleae::{SALEAE, SALEAE_EXTENSIONS};
pub use sigrok::{SIGROK, SIGROK_EXTENSIONS};

/// `module` with the readers of sigrok session files and of the exports of Logic 2.
pub fn add(module: Module) -> Module {
    module.reader(sigrok::Sigrok).reader(saleae::Saleae)
}
