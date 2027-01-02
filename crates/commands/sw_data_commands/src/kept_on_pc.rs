//! The places of this PC that the process has open (DATA-8).

use crate::host::DataHost;
use std::sync::Arc;
use sw_places::Places;
use sw_session_host::lock::locked;
use wire_weaver::call::Error;

/// The places of this PC; `None` for sessions in memory, which have no folder.
pub(crate) fn of(process: &impl DataHost) -> Option<Arc<Places>> {
    let library = process.folders().map(|folders| folders.root().join("library"))?;
    let mut places = locked(&process.desk().places);
    Some(Arc::clone(places.get_or_insert_with(|| Arc::new(Places::new(library)))))
}

/// [of], or why there are none.
pub(crate) fn needed(process: &impl DataHost) -> Result<Arc<Places>, Error> {
    of(process).ok_or_else(|| Error::unavailable(sw_session_host::calls::NO_FILES))
}
