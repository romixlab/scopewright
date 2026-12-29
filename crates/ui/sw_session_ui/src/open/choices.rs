//! What the person set of a reader last, for the next file (DATA-13). One [ReaderChoices] serves every window of the app; the
//! app saves it with its settings, so it is of this PC.

use std::sync::{Arc, Mutex, PoisonError};

/// What readers of data files start with, shared by the windows. A holder that panicked leaves one whole value.
#[derive(Clone, Debug, Default)]
pub struct ReaderChoices(Arc<Mutex<Option<String>>>);

impl ReaderChoices {
    /// The choices as saved: the code page of the texts of LabSpec files, by the name its reader gives it.
    pub fn new(code_page: Option<String>) -> Self {
        Self(Arc::new(Mutex::new(code_page)))
    }

    /// The code page the person chose last for LabSpec files; `None` where its reader finds it by itself.
    pub fn code_page(&self) -> Option<String> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Takes the code page a LabSpec file was taken in with; `None` where its reader found it by itself.
    pub fn use_code_page(&self, code_page: Option<String>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = code_page;
    }
}
