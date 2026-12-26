//! The files of a project on their way in and out.

use super::{Puts, Reads};
use eventfull_store::Store;
use std::sync::{Arc, Mutex, PoisonError};
use sw_data_api::{NewPartOwned, PartContentOwned};
use ww_si::Bytes;

/// The files that callers put into the project a session has open, and read from it, part by part.
#[derive(Default)]
pub struct Moving {
    puts: Mutex<Option<Arc<Puts>>>,
    reads: Arc<Reads>,
}

impl Moving {
    /// The files put into `store`, the one the session has now. Those of a store it had before are given up.
    pub fn puts(&self, store: &Arc<Store>) -> Arc<Puts> {
        let mut held = self.puts.lock().unwrap_or_else(PoisonError::into_inner);
        match held.as_ref().filter(|puts| puts.is_of(store)) {
            Some(puts) => Arc::clone(puts),
            None => Arc::clone(held.insert(Arc::new(Puts::new(store)))),
        }
    }

    /// The files read.
    pub fn reads(&self) -> Arc<Reads> {
        Arc::clone(&self.reads)
    }

    /// Gives up the files put in from connections that are not `connected` any more.
    pub fn end_gone(&self, connected: impl Fn(u64) -> bool) {
        let puts = self.puts.lock().unwrap_or_else(PoisonError::into_inner).clone();
        if let Some(puts) = puts {
            puts.end_gone(connected);
        }
    }
}

/// The bytes `part` adds to its file.
#[must_use]
pub fn adds(part: &NewPartOwned) -> Bytes<u64> {
    Bytes::new(match &part.content {
        PartContentOwned::Bytes(bytes) => bytes.len() as u64,
        PartContentOwned::Text(text) => text.len() as u64,
        PartContentOwned::Unknown(_) => 0,
    })
}
