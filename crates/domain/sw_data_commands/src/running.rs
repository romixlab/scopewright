//! How many imports, previews and tables of tracks run at once.

use std::sync::{Arc, Mutex};
use sw_data_jobs::{TRIES_MAX, TRIES_OF_ONE_MAX, TRIES_OF_OTHERS_MAX};
use sw_session_host::lock::locked;
use sw_step_tries::Caller;

/// The places of the imports, the previews and the tables of tracks that commands began: there are only so many at once. The
/// shares are those of the tries of steps.
#[derive(Default)]
pub struct Places(Mutex<Vec<(u64, Caller)>>);

/// A place in [Places], free again once this is dropped.
pub(crate) struct Taken {
    places: Arc<Places>,
    number: u64,
}

impl Places {
    /// A place for `caller`; `None` where its share, or that of all, is taken.
    pub(crate) fn take(self: &Arc<Self>, caller: Caller) -> Option<Taken> {
        let mut all = locked(&self.0);
        let own = all.iter().filter(|(_, one)| one.shares_with(caller)).count();
        let others = all.iter().filter(|(_, one)| !one.is_person).count();
        let is_share_full = own >= TRIES_OF_ONE_MAX || others >= TRIES_OF_OTHERS_MAX;
        if all.len() >= TRIES_MAX || (!caller.is_person && is_share_full) {
            return None;
        }
        let number = all.iter().map(|(number, _)| *number).max().map_or(0, |last| last.saturating_add(1));
        all.push((number, caller));
        Some(Taken { places: Arc::clone(self), number })
    }
}

impl Drop for Taken {
    fn drop(&mut self) {
        locked(&self.places.0).retain(|(number, _)| *number != self.number);
    }
}
