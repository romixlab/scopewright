//! The session's data as files of other programs (FILE-15).
//!
//! [open] gives the data a command names, [Modules] what it can be written as, [offers()] what of a track goes with
//! which. [Modules::choose] is a format with the settings in force, [preview()] a look at the export and [text] its cells
//! for the clipboard. [ready] names the files a format writes, and [Ready::write] writes them.

mod about;
mod error;
mod first;
mod frames;
mod items;
mod lane;
mod levels;
mod listed;
mod modules;
mod offers;
mod opened;
mod preview;
mod series;
mod settings;
mod spectrum;
mod starts;
mod table;

pub use error::{OpenError, WriteError};
pub use eventfull_export_host::{Cell, ExportError, Progress, Rows, Source, SourceError, api, is_there};
pub use modules::{BUILT_IN, Chosen, Installed, ModuleError, Modules, Pace};
pub use offers::offers;
pub use opened::{Opened, Ready, ready};
pub use preview::{preview, text, text_format};
pub use settings::{Layers, checked, defaults};
pub use starts::{Program, StartFailed, StartedBy, Starts, Stopping};

use sw_capture::Captures;
use sw_describe::Describers;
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

/// Whether `what` can be exported from `captures`, as far as that is known without reading the data: a quick check before
/// a job starts.
///
/// # Errors
///
/// [OpenError] when `what` asks for something the session does not hold.
pub fn check(captures: &Captures, what: &ExportWhatOwned) -> Result<(), OpenError> {
    match what {
        ExportWhatOwned::Spectrum(asked) => spectrum::check(captures.store(), asked).map(|_| ()),
        ExportWhatOwned::Series(asked) => series::check(captures, asked),
        ExportWhatOwned::Items(asked) => items::check(captures, asked),
        ExportWhatOwned::Frames(asked) => frames::check(captures, asked),
        ExportWhatOwned::Levels(asked) => levels::check(captures, asked),
        ExportWhatOwned::Unknown(_) => Err(OpenError::Refused(ExportRefused::UnknownKind)),
    }
}

/// The data of `what` in `captures`, which says it comes from `origin`; `describers` tell the items of the types they
/// know. It computes what it needs, so it is called off the UI thread.
///
/// # Errors
///
/// [OpenError] when `what` asks for something the session does not hold, or the store refuses a read.
pub fn open(captures: &Captures, what: &ExportWhatOwned, origin: &Origin, describers: &Describers) -> Result<Opened, OpenError> {
    match what {
        ExportWhatOwned::Spectrum(asked) => spectrum::open(captures, asked, origin),
        ExportWhatOwned::Series(asked) => series::open(captures, asked, origin),
        ExportWhatOwned::Items(asked) => items::open(captures, asked, origin, describers),
        ExportWhatOwned::Frames(asked) => frames::open(captures, asked, origin),
        ExportWhatOwned::Levels(asked) => levels::open(captures, asked, origin),
        ExportWhatOwned::Unknown(_) => Err(OpenError::Refused(ExportRefused::UnknownKind)),
    }
}
