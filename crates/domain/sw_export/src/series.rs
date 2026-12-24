//! The samples of a span of a series, in the type they were recorded in (FILE-16).

use crate::{OpenError, Opened, Origin};
use eventfull_export_host::api::TrackOwned;
use sw_api_types::TrackId;
use sw_capture::Captures;
use sw_session_api::{ExportRefused, SeriesExportOwned};

/// Why no series is offered.
const NOT_YET: &str = "This version does not export the samples of a series yet.";

/// All of `track` as the contract names it, read without its samples: what an offer asks each format of samples about.
///
/// # Errors
///
/// The sentence that says why the track is not exported as samples.
// TODO(FILE-16): read it from the series.
pub(crate) fn head(_captures: &Captures, _track: TrackId) -> Result<TrackOwned, &'static str> {
    Err(NOT_YET)
}

/// Whether `asked` can be read, as far as that is known without reading the samples.
// TODO(FILE-16): check the track and its channels.
pub(crate) fn check(_captures: &Captures, _asked: &SeriesExportOwned) -> Result<(), OpenError> {
    Err(OpenError::Refused(ExportRefused::UnknownKind))
}

/// The samples `asked` names in `captures`, which come from `origin`.
// TODO(FILE-16): read them.
pub(crate) fn open(_captures: &Captures, _asked: &SeriesExportOwned, _origin: &Origin) -> Result<Opened, OpenError> {
    Err(OpenError::Refused(ExportRefused::UnknownKind))
}
