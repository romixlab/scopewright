//! The items of a span of a track as a table: a row each, a column per field of their type (FILE-17).

use crate::{OpenError, Origin};
use eventfull_export_base::Source;
use sw_api_types::TrackId;
use sw_capture::Captures;
use sw_session_api::{ExportRefused, ItemsExport};

/// Why no items are offered.
const NOT_YET: &str = "This version does not export the items of a track yet.";

/// Why the items of `track` cannot be exported; `None`: they can.
// TODO(FILE-17): only a series has no items.
pub(crate) fn off(_captures: &Captures, _track: TrackId) -> Option<&'static str> {
    Some(NOT_YET)
}

/// Whether `asked` can be read, as far as that is known without reading the items.
// TODO(FILE-17): check the track.
pub(crate) fn check(_captures: &Captures, _asked: &ItemsExport) -> Result<(), OpenError> {
    Err(OpenError::Refused(ExportRefused::UnknownKind))
}

/// The table of the items `asked` names in `captures`, which come from `origin`.
// TODO(FILE-17): read them.
pub(crate) fn open(_captures: &Captures, _asked: &ItemsExport, _origin: &Origin) -> Result<Box<dyn Source>, OpenError> {
    Err(OpenError::Refused(ExportRefused::UnknownKind))
}
