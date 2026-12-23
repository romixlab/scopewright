//! The session's data as tables that files of other programs are written from (FILE-15).
//!
//! [open] gives the source of what a command names, [formats] what it can be written as, [options] the settings in
//! force, [preview()] a look at it and [text] its cells for the clipboard. `eventfull_export_core` writes it to a file.

mod error;
mod formats;
mod offers;
mod preview;
mod settings;
mod spectrum;

pub use error::OpenError;
pub use eventfull_export_core::{ExportError, Format, Head, Options, Progress, Source, Value, export};
pub use formats::{format, formats};
pub use offers::offers;
pub use preview::{preview, text};
pub use settings::{known, options, program};

use sw_capture::Captures;
use sw_session_api::{ExportRefused, ExportWhatOwned};

/// Where an export's data comes from, as its file says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origin {
    /// The project's name.
    pub project: String,
    /// The track's name, and the file it was read from where there is one.
    pub track: String,
    /// The app's version.
    pub app: String,
}

/// The source of `what` in `captures`, which says it comes from `origin`. It computes what it needs, so it is called
/// off the UI thread.
///
/// # Errors
///
/// [OpenError] when `what` asks for something the session does not hold, or the store refuses a read.
pub fn open(captures: &Captures, what: &ExportWhatOwned, origin: &Origin) -> Result<Box<dyn Source>, OpenError> {
    match what {
        ExportWhatOwned::Spectrum(asked) => Ok(Box::new(spectrum::SpectrumTable::open(captures, asked, origin)?)),
        ExportWhatOwned::Unknown(_) => Err(OpenError::Refused(ExportRefused::UnknownKind)),
    }
}
