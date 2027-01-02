//! The analyzers that take a capture: one at a time each, as a second one would replace the first in the device.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, PoisonError};
use sw_api_types::SourceRefOwned;

/// Which analyzers take a capture now, by role and path.
#[derive(Debug, Clone, Default)]
pub struct InUse(Arc<Mutex<BTreeSet<(String, String)>>>);

impl InUse {
    /// Takes `analyzer` until the guard is dropped; `None` while another capture has it.
    pub(crate) fn take(&self, analyzer: &SourceRefOwned) -> Option<Taken> {
        let key = (analyzer.role.0.as_str().to_owned(), analyzer.path.as_str().to_owned());
        let is_free = self.0.lock().unwrap_or_else(PoisonError::into_inner).insert(key.clone());
        is_free.then(|| Taken { all: self.clone(), key })
    }
}

/// An analyzer in use, until this is dropped.
#[derive(Debug)]
pub(crate) struct Taken {
    all: InUse,
    key: (String, String),
}

impl Drop for Taken {
    fn drop(&mut self) {
        self.all.0.lock().unwrap_or_else(PoisonError::into_inner).remove(&self.key);
    }
}
