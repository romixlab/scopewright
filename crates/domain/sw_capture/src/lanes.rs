//! The name of a lane, made in one place (TL-7): the timeline's head, the list of tracks, a picture, a link and an
//! export call a track the same.

use crate::Captures;
use core::fmt;
use eventfull_core::TrackId;
use eventfull_store::{Catalogue, Store, StoreError, Subscription, Tracks};
use std::sync::{Arc, Mutex, PoisonError};

/// The lanes of a store as of the last look, kept up by what changed since.
#[derive(Clone)]
pub(crate) struct Lanes(Arc<Mutex<Watched>>);

struct Watched {
    catalogue: Catalogue,
    changed: Subscription,
}

impl fmt::Debug for Lanes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Lanes").finish_non_exhaustive()
    }
}

impl Lanes {
    pub(crate) fn of(store: &Store) -> Self {
        let watched = Watched { catalogue: Catalogue::new(), changed: store.subscribe() };
        Self(Arc::new(Mutex::new(watched)))
    }
}

impl Captures {
    /// What the timeline knows of every track it shows or that is written now; `display` is the name of its lane.
    ///
    /// # Errors
    ///
    /// [StoreError] when the store does not read.
    pub fn lanes(&self) -> Result<Arc<Tracks>, StoreError> {
        // a panic inside leaves a catalogue that is only behind: made anew then
        let mut watched = self.lanes.0.lock().unwrap_or_else(PoisonError::into_inner);
        let Watched { catalogue, changed } = &mut *watched;
        let changes = changed.take();
        if let Err(error) = catalogue.refresh(self.store(), &changes) {
            // the changes taken are lost to this catalogue
            *catalogue = Catalogue::new();
            return Err(error);
        }
        Ok(Arc::clone(catalogue.tracks()))
    }

    /// The name on the head of the lane of `track`: its label, with what tells it from other lanes of that label, such
    /// as `Sound (file=ice.wav)`. `None` for a track no lane shows.
    pub fn lane_name(&self, track: TrackId) -> Option<String> {
        Some(self.lanes().ok()?.get(track)?.display.clone())
    }
}
