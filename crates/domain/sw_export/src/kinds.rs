//! The data of each kind of export.

use crate::{OpenError, Opened, Origin, datasets, frames, items, levels, series, spectrogram, spectrum};
use sw_capture::Captures;
use sw_describe::Describers;
use sw_exports_api::{ExportRefused, ExportWhatOwned};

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
        ExportWhatOwned::Spectrogram(asked) => spectrogram::check(captures, asked),
        ExportWhatOwned::Table(asked) => datasets::check(captures, &asked.path),
        ExportWhatOwned::Findings(asked) => datasets::check_findings(captures, &asked.path),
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
        ExportWhatOwned::Spectrogram(asked) => spectrogram::open(captures, asked, origin),
        ExportWhatOwned::Table(asked) => datasets::open(captures, &asked.path, origin),
        ExportWhatOwned::Findings(asked) => datasets::open_findings(captures, &asked.path, origin),
        ExportWhatOwned::Unknown(_) => Err(OpenError::Refused(ExportRefused::UnknownKind)),
    }
}
