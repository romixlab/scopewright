//! The session's data as files of other programs (FILE-15).
//!
//! [open] gives the data a command names, [formats] what it can be written as, [offers] what of a track goes with
//! which, [options] the settings in force, [preview()] a look at it and [text] its cells for the clipboard. [write]
//! carries it through a [Writer] to a file.

mod about;
mod error;
mod formats;
mod items;
mod lanes;
mod offers;
mod opened;
mod preview;
mod series;
mod settings;
mod spectrum;

pub use error::OpenError;
pub use eventfull_export_base::{ExportError, Head, Options, Progress, Source, Value};
pub use formats::{Writer, format, formats};
pub use offers::offers;
pub use opened::{Opened, WriteError, write};
pub use preview::{TEXT_FORMAT, TextError, preview, text};
pub use settings::{known, options, program};

use sw_capture::Captures;
use sw_session_api::{ExportRefused, ExportWhatOwned};

/// Where an export's data comes from, as its file says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origin {
    /// The project's name.
    pub project: String,
    /// The file the track was read from; `None` for a recorded one.
    pub file: Option<String>,
    /// The app's version.
    pub app: String,
}

/// Whether `what` can be exported from `captures` through `writer`, as far as that is known without reading the data: a
/// quick check before a job starts.
///
/// # Errors
///
/// [OpenError] when `what` asks for something the session does not hold, or the writer does not take it.
pub fn check(captures: &Captures, what: &ExportWhatOwned, writer: Writer) -> Result<(), OpenError> {
    if !writer.takes(what.kind().ok_or(OpenError::Refused(ExportRefused::UnknownKind))?) {
        return Err(OpenError::Refused(ExportRefused::WrongFormat));
    }
    match what {
        ExportWhatOwned::Spectrum(asked) => spectrum::check(captures.store(), asked).map(|_| ()),
        ExportWhatOwned::Series(asked) => series::check(captures, asked),
        ExportWhatOwned::Items(asked) => items::check(captures, asked),
        ExportWhatOwned::Frames(asked) => lanes::check_frames(captures, asked),
        ExportWhatOwned::Levels(asked) => lanes::check_levels(captures, asked),
        ExportWhatOwned::Unknown(_) => Err(OpenError::Refused(ExportRefused::UnknownKind)),
    }
}

/// The data of `what` in `captures`, which says it comes from `origin`. It computes what it needs, so it is called off
/// the UI thread.
///
/// # Errors
///
/// [OpenError] when `what` asks for something the session does not hold, or the store refuses a read.
pub fn open(captures: &Captures, what: &ExportWhatOwned, origin: &Origin) -> Result<Opened, OpenError> {
    Ok(match what {
        ExportWhatOwned::Spectrum(asked) => Opened::Table(Box::new(spectrum::SpectrumTable::open(captures, asked, origin)?)),
        ExportWhatOwned::Series(asked) => Opened::Samples(series::open(captures, asked, origin)?),
        ExportWhatOwned::Items(asked) => Opened::Table(items::open(captures, asked, origin)?),
        ExportWhatOwned::Frames(asked) => Opened::Frames(lanes::open_frames(captures, asked, origin)?),
        ExportWhatOwned::Levels(asked) => Opened::Levels(lanes::open_levels(captures, asked, origin)?),
        ExportWhatOwned::Unknown(_) => return Err(OpenError::Refused(ExportRefused::UnknownKind)),
    })
}
